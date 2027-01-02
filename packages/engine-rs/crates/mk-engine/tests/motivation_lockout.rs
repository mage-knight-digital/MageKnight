use mk_data::cards::{CARD_CIRCLET_OF_PROFICIENCY, CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS};
use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_FIRE_MAGIC, SKILL_ARYTHEA_DARK_PATHS, SKILL_ARYTHEA_MOTIVATION,
    SKILL_GOLDYX_MOTIVATION, SKILL_NOROWAS_MOTIVATION, SKILL_TOVAK_MOTIVATION,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::legal_actions::{enumerate_legal_actions_with_undo, interactive_player_id};
use mk_engine::setup::create_multiplayer_game;
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    Hero, PvpCombatPhase, PvpDefenderAttendance, RoundPhase, SidewaysAs, TimeOfDay,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, SkillId, TacticId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, EffectMode, PendingCircletOfProficiency};
use mk_types::state::GameState;

fn apply_ok(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|err| {
        let avail = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
        panic!(
            "expected legal action {action:?} for seat {player_idx} to succeed, got {err:?}; available={avail:?}"
        )
    });
}

fn legal_actions(state: &GameState, undo: &UndoStack, player_idx: usize) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, player_idx, undo).actions
}

fn active_seat(state: &GameState) -> usize {
    let id = interactive_player_id(state).expect("interactive player id");
    state
        .players
        .iter()
        .position(|p| p.id == *id)
        .expect("interactive player in players")
}

fn select_tactics_for_order(
    state: &mut GameState,
    undo: &mut UndoStack,
    tactic_for_p0: &str,
    tactic_for_p1: &str,
) {
    for _ in 0..2 {
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        let selector_id = state
            .current_tactic_selector
            .clone()
            .expect("current tactic selector");
        let sel_idx = state
            .players
            .iter()
            .position(|p| p.id == selector_id)
            .expect("selector player index");
        let tactic_id = if sel_idx == 0 {
            tactic_for_p0
        } else {
            tactic_for_p1
        };
        apply_ok(
            state,
            undo,
            sel_idx,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(tactic_id),
            },
        );
    }
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
}

fn play_first_card_sideways_and_end_turn(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
) {
    let card_id = state.players[player_idx].hand[0].clone();
    apply_ok(
        state,
        undo,
        player_idx,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id,
            sideways_as: SidewaysAs::Move,
        },
    );
    apply_ok(state, undo, player_idx, &LegalAction::EndTurn);
}

fn use_skill_action(skill_id: &str) -> LegalAction {
    LegalAction::UseSkill {
        skill_id: SkillId::from(skill_id),
    }
}

fn run_p0_skill_then_p1_turn(p0_skill_to_use: &str) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC));
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MOTIVATION));

    apply_ok(&mut state, &mut undo, 0, &use_skill_action(p0_skill_to_use));
    if state.players[0].pending.has_active() {
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }

    play_first_card_sideways_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(active_seat(&state), 1, "P1 should now be active");
    (state, undo)
}

#[test]
fn p0_using_motivation_does_not_lock_out_p1_motivation() {
    let (mut state, mut undo) = run_p0_skill_then_p1_turn(SKILL_ARYTHEA_MOTIVATION);
    let p1_use_motivation = use_skill_action(SKILL_TOVAK_MOTIVATION);
    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        p1_actions.contains(&p1_use_motivation),
        "P1 must be offered their own unused Motivation skill after P0 used P0's Motivation; got {p1_actions:?}"
    );

    let hand_before = state.players[1].hand.len();
    apply_ok(&mut state, &mut undo, 1, &p1_use_motivation);
    assert_eq!(
        state.players[1].hand.len(),
        hand_before + 2,
        "P1's Motivation must draw 2 cards"
    );
    assert!(
        state.players[1]
            .skill_cooldowns
            .used_this_round
            .contains(&SkillId::from(SKILL_TOVAK_MOTIVATION)),
        "P1's Motivation must be recorded on P1's round cooldown"
    );
}

#[test]
fn control_non_motivation_once_per_round_skill_by_p0_allows_p1_motivation() {
    let (mut state, mut undo) = run_p0_skill_then_p1_turn(SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    let p1_use_motivation = use_skill_action(SKILL_TOVAK_MOTIVATION);
    assert!(
        legal_actions(&state, &undo, 1).contains(&p1_use_motivation),
        "Control: P1 must be offered Motivation after P0 used a non-Motivation OncePerRound skill"
    );

    let hand_before = state.players[1].hand.len();
    apply_ok(&mut state, &mut undo, 1, &p1_use_motivation);
    assert_eq!(state.players[1].hand.len(), hand_before + 2);
}

#[test]
fn same_player_holding_two_motivations_locked_out_same_turn_then_allowed_next_turn() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    // P0 holds two Motivation skills (e.g., own + drafted from Common Skills); P1 holds one.
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MOTIVATION));
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_MOTIVATION));

    let p0_first = use_skill_action(SKILL_ARYTHEA_MOTIVATION);
    let p0_second = use_skill_action(SKILL_TOVAK_MOTIVATION);
    let p1_motivation = use_skill_action(SKILL_GOLDYX_MOTIVATION);

    let p0_initial = legal_actions(&state, &undo, 0);
    assert!(p0_initial.contains(&p0_first));
    assert!(p0_initial.contains(&p0_second));

    // Turn 1: P0 activates first Motivation.
    let p0_hand_before = state.players[0].hand.len();
    apply_ok(&mut state, &mut undo, 0, &p0_first);
    assert_eq!(state.players[0].hand.len(), p0_hand_before + 2);

    // Enumeration and direct execution must both reject chaining P0's second Motivation on Turn 1.
    let p0_after = legal_actions(&state, &undo, 0);
    assert!(
        !p0_after.contains(&p0_first) && !p0_after.contains(&p0_second),
        "P0 must not be offered any Motivation skill again on the same turn; got {p0_after:?}"
    );
    let hand_snapshot = state.players[0].hand.clone();
    let deck_snapshot = state.players[0].deck.clone();
    let round_cd_snapshot = state.players[0].skill_cooldowns.used_this_round.clone();
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(&mut state, &mut undo, 0, &p0_second, epoch).is_err(),
        "Direct execution must reject chaining a second Motivation on the same turn"
    );
    assert_eq!(state.players[0].hand, hand_snapshot);
    assert_eq!(state.players[0].deck, deck_snapshot);
    assert_eq!(
        state.players[0].skill_cooldowns.used_this_round,
        round_cd_snapshot
    );

    // P0 ends Turn 1 -> P1 can use P1's own Motivation on Turn 1 and end turn.
    play_first_card_sideways_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(active_seat(&state), 1);
    assert!(legal_actions(&state, &undo, 1).contains(&p1_motivation));
    let p1_hand_before = state.players[1].hand.len();
    apply_ok(&mut state, &mut undo, 1, &p1_motivation);
    assert_eq!(state.players[1].hand.len(), p1_hand_before + 2);
    play_first_card_sideways_and_end_turn(&mut state, &mut undo, 1);

    // P0's Turn 2: first Motivation stays flipped for the round, while second Motivation unlocks.
    assert_eq!(active_seat(&state), 0);
    let p0_turn2 = legal_actions(&state, &undo, 0);
    assert!(
        !p0_turn2.contains(&p0_first),
        "First Motivation must remain flipped for the rest of the round"
    );
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(&mut state, &mut undo, 0, &p0_first, epoch).is_err(),
        "Direct execution must reject reusing a flipped Motivation in the same round"
    );
    assert!(
        p0_turn2.contains(&p0_second),
        "P0's second unused Motivation must unlock on P0's next turn; got {p0_turn2:?}"
    );
    let p0_hand_turn2 = state.players[0].hand.len();
    apply_ok(&mut state, &mut undo, 0, &p0_second);
    assert_eq!(state.players[0].hand.len(), p0_hand_turn2 + 2);
}

#[test]
fn motivation_in_pvp_defender_attendance_locks_defender_through_next_turn_while_other_player_unaffected()
{
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    let portal = HexCoord::new(0, 0);
    let battle_hex = portal
        .neighbors()
        .into_iter()
        .find(|&coord| {
            state.map.hexes.get(&coord.key()).is_some_and(|h| {
                h.site.is_none()
                    && h.enemies.is_empty()
                    && mk_engine::movement::get_terrain_cost(h.terrain, TimeOfDay::Day).is_some()
            })
        })
        .expect("passable adjacent hex to portal");

    state.players[1].position = Some(battle_hex);
    state.players[0].move_points = 5;
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MOTIVATION));
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_MOTIVATION));
    // Ensure P1 has enough cards in deck for both Motivation draws across turns.
    state.players[1].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
    ];

    // P0 activates Motivation on Turn 1 (P0's lockout is currently active), then initiates PvP on P1.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &use_skill_action(SKILL_ARYTHEA_MOTIVATION),
    );
    let move_action = legal_actions(&state, &undo, 0)
        .into_iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == battle_hex))
        .expect("P0 Move onto P1's hex");
    apply_ok(&mut state, &mut undo, 0, &move_action);
    let p1_id = state.players[1].id.clone();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: p1_id,
        },
    );
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::DefenderAttendance)
    );

    // Even while P0's Motivation lockout is active on this same turn, P1 can use P1's Motivation.
    let p1_first = use_skill_action(SKILL_TOVAK_MOTIVATION);
    let p1_second = use_skill_action(SKILL_NOROWAS_MOTIVATION);
    let att_before = legal_actions(&state, &undo, 1);
    assert!(
        att_before.contains(&p1_first) && att_before.contains(&p1_second),
        "Defender P1 must be offered both unused Motivations in DefenderAttendance even while P0 is locked out; got {att_before:?}"
    );

    // P1 activates first Motivation during DefenderAttendance.
    let p1_hand_before = state.players[1].hand.len();
    apply_ok(&mut state, &mut undo, 1, &p1_first);
    assert_eq!(state.players[1].hand.len(), p1_hand_before + 2);

    // Immediately still in DefenderAttendance, P1's second Motivation is locked out.
    let att_after = legal_actions(&state, &undo, 1);
    assert!(
        !att_after.contains(&p1_second),
        "Defender P1 must not chain a second Motivation in DefenderAttendance; got {att_after:?}"
    );
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 1, &p1_second, epoch).is_err());

    // P1 chooses Partial Attendance and both players pass PvP combat without attacking.
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    for _ in 0..8 {
        if state.pvp_combat.is_none() {
            break;
        }
        let seat = active_seat(&state);
        apply_ok(&mut state, &mut undo, seat, &LegalAction::EndCombatPhase);
    }
    assert!(state.pvp_combat.is_none(), "PvP combat should end cleanly");

    // P0 finishes Turn 1 (PvP combat already satisfied P0's turn action) -> P1's next turn starts.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(active_seat(&state), 1);

    // Because P1 used Motivation before their turn (Partial Attendance), P1 remains locked out
    // of using another Motivation until the end of P1's next turn.
    let p1_turn1_actions = legal_actions(&state, &undo, 1);
    assert!(
        !p1_turn1_actions.contains(&p1_second),
        "P1 used Motivation before their turn and must stay locked out during their next turn; got {p1_turn1_actions:?}"
    );
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 1, &p1_second, epoch).is_err());

    // Finish P1's Turn 1 and P0's Turn 2 -> P1's Turn 2 begins with lockout cleared.
    play_first_card_sideways_and_end_turn(&mut state, &mut undo, 1);
    assert_eq!(active_seat(&state), 0);
    play_first_card_sideways_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(active_seat(&state), 1);

    let p1_turn2_actions = legal_actions(&state, &undo, 1);
    assert!(
        !p1_turn2_actions.contains(&p1_first),
        "P1's first Motivation must remain flipped for the rest of the round"
    );
    assert!(
        p1_turn2_actions.contains(&p1_second),
        "P1's second unused Motivation must unlock after the end of P1's next turn; got {p1_turn2_actions:?}"
    );
    let p1_hand_turn2 = state.players[1].hand.len();
    apply_ok(&mut state, &mut undo, 1, &p1_second);
    assert_eq!(state.players[1].hand.len(), p1_hand_turn2 + 2);
}

#[test]
fn circlet_of_proficiency_respects_and_sets_per_player_motivation_lockout() {
    // Part A: Owned Motivation blocks borrowing Motivation via Circlet on the same turn
    // (both in Circlet skill enumeration and in direct ResolveCircletOfProficiency execution).
    {
        let mut state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            full_conquest_2p(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        let mut undo = UndoStack::new();
        select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

        state.players[0]
            .skills
            .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
        state.offers.common_skills = vec![
            SkillId::from(SKILL_GOLDYX_MOTIVATION),
            SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        ];
        state.players[0]
            .hand
            .insert(0, CardId::from(CARD_CIRCLET_OF_PROFICIENCY));

        apply_ok(
            &mut state,
            &mut undo,
            0,
            &use_skill_action(SKILL_ARYTHEA_MOTIVATION),
        );
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        let available = match &state.players[0].pending.active {
            Some(ActivePending::CircletOfProficiency(p)) => p.available_skills.clone(),
            other => panic!("expected CircletOfProficiency pending, got {other:?}"),
        };
        assert!(
            !available
                .iter()
                .any(|s| mk_data::skills::is_motivation_skill(s.as_str())),
            "Circlet must not offer Motivation skills while this player's Motivation lockout is active; got {available:?}"
        );
        assert!(
            available
                .iter()
                .any(|s| s.as_str() == SKILL_ARYTHEA_DARK_PATHS),
            "Non-Motivation common skills must still be borrowable; got {available:?}"
        );

        // Direct ResolveCircletOfProficiency against a seeded Motivation must fail and restore pending.
        state.players[0].pending.active = Some(ActivePending::CircletOfProficiency(
            PendingCircletOfProficiency {
                mode: EffectMode::Basic,
                available_skills: vec![SkillId::from(SKILL_GOLDYX_MOTIVATION)],
            },
        ));
        let epoch = state.action_epoch;
        assert!(
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
                epoch,
            )
            .is_err(),
            "Direct Circlet borrow of Motivation must fail while lockout is active"
        );
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::CircletOfProficiency(_))
            ),
            "Failed ResolveCircletOfProficiency must restore pending.active"
        );
    }

    // Part B: Borrowing Motivation via Circlet locks out P0's own Motivation this turn without
    // flipping P0's own Motivation token or blocking P1's Motivation, and unlocks P0 on Turn 2.
    {
        let mut state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            full_conquest_2p(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        let mut undo = UndoStack::new();
        select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

        state.players[0]
            .skills
            .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
        state.players[1]
            .skills
            .push(SkillId::from(SKILL_TOVAK_MOTIVATION));
        state.offers.common_skills = vec![SkillId::from(SKILL_GOLDYX_MOTIVATION)];
        state.players[0]
            .hand
            .insert(0, CardId::from(CARD_CIRCLET_OF_PROFICIENCY));

        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        let selection_index = match &state.players[0].pending.active {
            Some(ActivePending::CircletOfProficiency(p)) => p
                .available_skills
                .iter()
                .position(|s| s.as_str() == SKILL_GOLDYX_MOTIVATION)
                .expect("Goldyx Motivation must be borrowable via Circlet"),
            other => panic!("expected CircletOfProficiency pending, got {other:?}"),
        };
        let hand_before = state.players[0].hand.len();
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCircletOfProficiency { selection_index },
        );
        assert_eq!(state.players[0].hand.len(), hand_before + 2);
        assert!(
            state.players[0].skill_cooldowns.used_this_round.is_empty(),
            "Borrowing Motivation via Circlet must not flip P0's own round cooldowns"
        );

        let p0_own = use_skill_action(SKILL_ARYTHEA_MOTIVATION);
        assert!(
            !legal_actions(&state, &undo, 0).contains(&p0_own),
            "P0 must not activate own Motivation on the same turn after borrowing Motivation via Circlet"
        );
        let epoch = state.action_epoch;
        assert!(apply_legal_action(&mut state, &mut undo, 0, &p0_own, epoch).is_err());

        // End P0's Turn 1 -> P1's Motivation is unaffected.
        apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
        assert_eq!(active_seat(&state), 1);
        let p1_own = use_skill_action(SKILL_TOVAK_MOTIVATION);
        assert!(legal_actions(&state, &undo, 1).contains(&p1_own));
        let p1_hand_before = state.players[1].hand.len();
        apply_ok(&mut state, &mut undo, 1, &p1_own);
        assert_eq!(state.players[1].hand.len(), p1_hand_before + 2);
        play_first_card_sideways_and_end_turn(&mut state, &mut undo, 1);

        // On P0's Turn 2, P0's own unflipped Motivation is available and draws 2 cards.
        assert_eq!(active_seat(&state), 0);
        assert!(
            legal_actions(&state, &undo, 0).contains(&p0_own),
            "P0's own unflipped Motivation must be usable on Turn 2 after borrowing on Turn 1"
        );
        let p0_hand_turn2 = state.players[0].hand.len();
        apply_ok(&mut state, &mut undo, 0, &p0_own);
        assert_eq!(state.players[0].hand.len(), p0_hand_turn2 + 2);
    }
}
