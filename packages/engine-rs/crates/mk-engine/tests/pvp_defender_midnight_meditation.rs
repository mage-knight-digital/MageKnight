//! Regression and control tests for Issue #1937:
//! Enumerating and executing `ActivateTactic` for unflipped Night tactic
//! `Midnight Meditation` during `PvpCombatPhase::DefenderAttendance`.

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_CONCENTRATION, CARD_DETERMINATION, CARD_FIREBALL, CARD_MARCH, CARD_RAGE, CARD_STAMINA,
    CARD_SWIFTNESS, CARD_TRANQUILITY, CARD_WOUND,
};
use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_FROM_THE_DUSK, TACTIC_LONG_NIGHT, TACTIC_MIDNIGHT_MEDITATION,
    TACTIC_SPARING_POWER, TACTIC_THE_RIGHT_MOMENT,
};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::{end_turn, EndTurnResult};
use mk_engine::legal_actions::{
    active_player_id, enumerate_legal_actions_with_undo, interactive_player_id,
};
use mk_engine::pvp::defender_can_fully_attend;
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    Hero, ManaColor, PvpCombatPhase, PvpDefenderAttendance, RoundPhase, SidewaysAs, SiteType,
    Terrain, TileId, TimeOfDay,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, TacticId};
use mk_types::legal_action::{LegalAction, TacticDecisionData};
use mk_types::pending::{ActivePending, SubsetSelectionKind};
use mk_types::state::{GameState, HexState, MasterOfChaosState, PlayerFlags, Site};

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Vec<GameEvent> {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|err| {
            let avail = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
            panic!(
                "expected legal action {action:?} for seat {player_idx} to succeed, got {err:?}; available={avail:?}"
            )
        })
        .events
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

/// Pure `from_setup` trace (zero state injection) driving Round 1 Day into Round 2 Night
/// PvP `DefenderAttendance` where P0 is aggressor (`From The Dusk`) and P1 is defender
/// holding `p1_night_tactic`.
fn reach_night_round2_pvp_from_setup(p1_night_tactic: &str) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();

    select_tactics_for_order(
        &mut state,
        &mut undo,
        TACTIC_THE_RIGHT_MOMENT,
        TACTIC_EARLY_BIRD,
    );

    let portal = HexCoord::new(0, 0);
    let mut p1_target_hex: Option<HexCoord> = None;

    for _step in 0..400 {
        if state.round == 2 && state.round_phase == RoundPhase::TacticsSelection {
            break;
        }
        let seat = active_seat(&state);
        let actions = legal_actions(&state, &undo, seat);

        if seat == 1 && p1_target_hex.is_none() {
            if let Some(mv) = actions.iter().find(|a| {
                matches!(
                    a,
                    LegalAction::Move { target, .. }
                        if *target != portal
                            && target.distance(portal) == 1
                            && state.map.hexes.get(&target.key()).is_some_and(|h| {
                                h.site.is_none() && h.enemies.is_empty()
                            })
                )
            }) {
                if let LegalAction::Move { target, .. } = *mv {
                    p1_target_hex = Some(target);
                }
                apply_ok(&mut state, &mut undo, seat, mv);
                continue;
            }
        }

        let chosen = actions
            .iter()
            .find(|a| matches!(a, LegalAction::AnnounceEndOfRound))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::ForfeitTurn)))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::DeclinePlunder)))
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::PlayCardSideways {
                            sideways_as: SidewaysAs::Move,
                            ..
                        }
                    )
                })
            })
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::CompleteRest { .. }))
            })
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::EndTurn)))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::DeclareRest)))
            .cloned()
            .unwrap_or_else(|| {
                panic!("stuck advancing Round 1 for seat {seat}; actions={actions:?}")
            });

        apply_ok(&mut state, &mut undo, seat, &chosen);
    }

    assert_eq!(state.round, 2, "must reach Round 2 purely from setup");
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    let p1_hex = p1_target_hex.expect("P1 must have stepped off Portal in Round 1");
    assert_eq!(state.players[0].position, Some(portal));
    assert_eq!(state.players[1].position, Some(p1_hex));

    select_tactics_for_order(&mut state, &mut undo, TACTIC_FROM_THE_DUSK, p1_night_tactic);
    assert_eq!(active_seat(&state), 0, "P0 acts first in Night Round 2");

    let p1_id = state.players[1].id.clone();
    for _ in 0..10 {
        if state.pvp_combat.is_some() {
            break;
        }
        let actions = legal_actions(&state, &undo, 0);
        if actions.contains(&LegalAction::InitiatePvp {
            target_player_id: p1_id.clone(),
        }) {
            apply_ok(
                &mut state,
                &mut undo,
                0,
                &LegalAction::InitiatePvp {
                    target_player_id: p1_id.clone(),
                },
            );
            break;
        }
        if let Some(mv) = actions
            .iter()
            .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == p1_hex))
            .cloned()
        {
            apply_ok(&mut state, &mut undo, 0, &mv);
            continue;
        }
        let play_move = actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH
                )
            })
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::PlayCardSideways {
                            sideways_as: SidewaysAs::Move,
                            ..
                        }
                    )
                })
            })
            .cloned()
            .unwrap_or_else(|| panic!("P0 needs Move to step onto P1's hex; actions={actions:?}"));
        apply_ok(&mut state, &mut undo, 0, &play_move);
    }

    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::DefenderAttendance),
        "P0 moving onto P1 must enter PvP DefenderAttendance purely from setup"
    );
    (state, undo)
}

/// Set up a 2P Night game positioned on a shared non-exempt Plains hex ready to
/// call `InitiatePvp` from P0 (aggressor) against P1 (defender).
fn setup_night_pvp_hex(seed: u32, site_type: Option<SiteType>) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.time_of_day = TimeOfDay::Night;
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id == &state.players[0].id)
        .expect("P0 in turn_order") as u32;
    for player in &mut state.players {
        player.pending = Default::default();
    }

    let origin = HexCoord::new(0, 0);
    let hex = HexCoord::new(1, 0);
    for coord in [origin, hex] {
        let entry = state.map.hexes.entry(coord.key()).or_insert_with(|| HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            enemies: ArrayVec::new(),
            rampaging_enemies: ArrayVec::new(),
            shield_tokens: Vec::new(),
            ruins_token: None,
        });
        entry.terrain = Terrain::Plains;
        entry.enemies.clear();
        entry.rampaging_enemies.clear();
        entry.site = if coord == hex {
            site_type.map(|st| Site {
                site_type: st,
                owner: None,
                is_conquered: false,
                is_burned: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
                is_secret: false,
            })
        } else {
            None
        };
    }

    state.players[0].position = Some(hex);
    state.players[0].last_move_from = Some(origin);
    state.players[1].position = Some(hex);

    (state, UndoStack::new())
}

fn initiate_pvp_on_p1(state: &mut GameState, undo: &mut UndoStack) {
    let target_player_id = state.players[1].id.clone();
    apply_ok(
        state,
        undo,
        0,
        &LegalAction::InitiatePvp { target_player_id },
    );
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::DefenderAttendance)
    );
}

fn pass_pvp_to_draw(state: &mut GameState, undo: &mut UndoStack) {
    for _ in 0..8 {
        if state.pvp_combat.is_none() {
            return;
        }
        let active_id = active_player_id(state).expect("active PvP player").clone();
        let seat = state
            .players
            .iter()
            .position(|p| p.id == active_id)
            .expect("active PvP seat");
        apply_ok(state, undo, seat, &LegalAction::EndCombatPhase);
    }
    assert!(
        state.pvp_combat.is_none(),
        "PvP combat should conclude cleanly after double passes"
    );
}

#[test]
fn defender_attendance_offers_and_resolves_midnight_meditation_from_setup() {
    let (mut state, mut undo) = reach_night_round2_pvp_from_setup(TACTIC_MIDNIGHT_MEDITATION);

    let p0_actions = legal_actions(&state, &undo, 0);
    assert!(
        p0_actions.is_empty(),
        "Aggressor must have no legal actions during DefenderAttendance; got {p0_actions:?}"
    );

    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        p1_actions.contains(&LegalAction::ActivateTactic),
        "Defender holding unflipped Midnight Meditation must be offered ActivateTactic during PvP DefenderAttendance; got {p1_actions:?}"
    );
    assert!(p1_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Partial,
    }));

    let hand_len_before = state.players[1].hand.len();
    let deck_len_before = state.players[1].deck.len();
    let discard_before = state.players[1].discard.clone();
    let rng_before = state.rng;
    assert!(hand_len_before >= 2, "defender starts Night Round 2 with a full hand");

    // 1. Activate Midnight Meditation via checked action.
    apply_ok(&mut state, &mut undo, 1, &LegalAction::ActivateTactic);
    assert!(state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert!(!undo.can_undo(), "ActivateTactic must checkpoint undo");
    assert_eq!(
        interactive_player_id(&state),
        Some(&state.players[1].id),
        "Defender owns the active MidnightMeditation SubsetSelection"
    );
    match &state.players[1].pending.active {
        Some(ActivePending::SubsetSelection(ss)) => {
            assert_eq!(ss.kind, SubsetSelectionKind::MidnightMeditation);
            assert_eq!(ss.pool_size, hand_len_before);
            assert_eq!(ss.max_selections, 5.min(hand_len_before));
            assert_eq!(ss.min_selections, 0);
            assert!(ss.selected.is_empty());
        }
        other => panic!("expected MidnightMeditation SubsetSelection, got {other:?}"),
    }

    // 2. While SubsetSelection is active, ChoosePvpAttendance and Undo must be omitted,
    //    aggressor must stay gated, and direct ChoosePvpAttendance must be rejected.
    assert!(legal_actions(&state, &undo, 0).is_empty());
    let mid_actions = legal_actions(&state, &undo, 1);
    assert!(
        mid_actions.iter().all(|a| matches!(
            a,
            LegalAction::SubsetSelect { .. } | LegalAction::SubsetConfirm
        )),
        "only SubsetSelect and SubsetConfirm may be offered during MidnightMeditation; got {mid_actions:?}"
    );
    let direct_attendance_epoch = state.action_epoch;
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ChoosePvpAttendance {
                attendance: PvpDefenderAttendance::Partial,
            },
            direct_attendance_epoch,
        )
        .is_err(),
        "direct ChoosePvpAttendance must be rejected while MidnightMeditation SubsetSelection is active"
    );

    // 3. Select 2 cards and confirm; must stay in DefenderAttendance with tactic flipped.
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 0 });
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 1 });
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetConfirm);

    assert!(!state.players[1].pending.has_active());
    assert_eq!(state.players[1].hand.len(), hand_len_before);
    assert_eq!(state.players[1].deck.len(), deck_len_before);
    assert_eq!(
        state.players[1].discard, discard_before,
        "Midnight Meditation must leave the discard pile untouched"
    );
    assert_ne!(state.rng, rng_before, "shuffling cards into deck must advance RNG");
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| (p.phase, p.defender_attendance)),
        Some((PvpCombatPhase::DefenderAttendance, None))
    );

    let post_actions = legal_actions(&state, &undo, 1);
    assert!(
        !post_actions.contains(&LegalAction::ActivateTactic),
        "flipped Midnight Meditation must not be re-offered; got {post_actions:?}"
    );
    assert!(post_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Partial,
    }));
    assert!(
        defender_can_fully_attend(&state.players[1]),
        "Tovak holds non-Wound cards in Night Round 2 on seed 42; hand={:?}",
        state.players[1].hand
    );
    assert!(post_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Full,
    }));
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
    );
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::RangedSiege)
    );
}

#[test]
fn control_defender_attendance_offers_sparing_power_from_setup() {
    let (state, undo) = reach_night_round2_pvp_from_setup(TACTIC_SPARING_POWER);
    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        p1_actions.iter().any(|a| matches!(
            a,
            LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::SparingPowerStash | TacticDecisionData::SparingPowerTake
            }
        )),
        "Control: Sparing Power must be offered in PvP DefenderAttendance; got {p1_actions:?}"
    );
    assert!(!p1_actions.contains(&LegalAction::ActivateTactic));
}

#[test]
fn midnight_meditation_unlocks_full_attendance_from_all_wounds_hand() {
    let (mut state, mut undo) = setup_night_pvp_hex(101, None);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    // All-Wounds hand (3 Wounds) with 5 non-Wounds in deck: drawing 3 cards from 8 cards
    // where 5 are non-Wounds lets us verify Full Attendance unlocks once a non-Wound is drawn.
    state.players[1].hand = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    state.players[1].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_DETERMINATION),
    ];
    let expected_discard = vec![CardId::from(CARD_TRANQUILITY)];
    state.players[1].discard = expected_discard.clone();

    initiate_pvp_on_p1(&mut state, &mut undo);

    // Before Midnight Meditation: Full Attendance is blocked by all-Wounds hand,
    // while ActivateTactic and Partial Attendance are offered.
    assert!(!defender_can_fully_attend(&state.players[1]));
    let pre_actions = legal_actions(&state, &undo, 1);
    assert!(pre_actions.contains(&LegalAction::ActivateTactic));
    assert!(!pre_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Full,
    }));
    assert!(pre_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Partial,
    }));

    // Activate and select all 3 Wounds (max_selections == 3 -> auto-confirms on 3rd select).
    apply_ok(&mut state, &mut undo, 1, &LegalAction::ActivateTactic);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 0 });
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 1 });
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 2 });

    assert!(
        !state.players[1].pending.has_active(),
        "selecting min(5, hand_len) cards must auto-confirm MidnightMeditation"
    );
    assert_eq!(state.players[1].hand.len(), 3);
    assert_eq!(state.players[1].deck.len(), 5);
    assert_eq!(state.players[1].discard, expected_discard);
    assert!(
        defender_can_fully_attend(&state.players[1]),
        "drawing 3 cards from 5 non-Wounds + 3 Wounds on seed 101 must yield a non-Wound; hand={:?}",
        state.players[1].hand
    );

    // Full Attendance is now unlocked and cleanly transitions to RangedSiege.
    let post_actions = legal_actions(&state, &undo, 1);
    assert!(!post_actions.contains(&LegalAction::ActivateTactic));
    assert!(post_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Full,
    }));
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
    );
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::RangedSiege)
    );
    assert_eq!(
        state
            .pvp_combat
            .as_ref()
            .and_then(|p| p.current_attacker_id.as_ref()),
        Some(&state.players[1].id)
    );
}

#[test]
fn midnight_meditation_zero_selection_and_five_card_cap_in_defender_attendance() {
    // Subcase A: 0 cards selected flips tactic, leaves hand/deck/discard untouched,
    // and keeps Full Attendance locked on an all-Wounds hand.
    let (mut state, mut undo) = setup_night_pvp_hex(102, None);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    let expected_hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    let expected_deck = vec![CardId::from(CARD_MARCH)];
    let expected_discard = vec![CardId::from(CARD_RAGE)];
    state.players[1].hand = expected_hand.clone();
    state.players[1].deck = expected_deck.clone();
    state.players[1].discard = expected_discard.clone();

    initiate_pvp_on_p1(&mut state, &mut undo);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::ActivateTactic);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetConfirm);

    assert!(state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert!(!state.players[1].pending.has_active());
    assert_eq!(state.players[1].hand, expected_hand);
    assert_eq!(state.players[1].deck, expected_deck);
    assert_eq!(state.players[1].discard, expected_discard);
    let post_actions = legal_actions(&state, &undo, 1);
    assert!(!post_actions.contains(&LegalAction::ActivateTactic));
    assert!(!post_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Full,
    }));
    assert!(post_actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Partial,
    }));

    // Subcase B: 6-card hand caps max_selections at 5 and preserves the unselected 6th card.
    let (mut state6, mut undo6) = setup_night_pvp_hex(103, None);
    state6.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state6.players[1].hand = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_FIREBALL),
    ];
    state6.players[1].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
    ];

    initiate_pvp_on_p1(&mut state6, &mut undo6);
    apply_ok(&mut state6, &mut undo6, 1, &LegalAction::ActivateTactic);
    match &state6.players[1].pending.active {
        Some(ActivePending::SubsetSelection(ss)) => {
            assert_eq!(ss.kind, SubsetSelectionKind::MidnightMeditation);
            assert_eq!(ss.pool_size, 6);
            assert_eq!(ss.max_selections, 5);
        }
        other => panic!("expected MidnightMeditation SubsetSelection, got {other:?}"),
    }
    for idx in 0..5 {
        apply_ok(
            &mut state6,
            &mut undo6,
            1,
            &LegalAction::SubsetSelect { index: idx },
        );
    }
    assert!(!state6.players[1].pending.has_active());
    assert_eq!(state6.players[1].hand.len(), 6);
    assert_eq!(state6.players[1].deck.len(), 3);
    assert!(
        state6.players[1].hand.contains(&CardId::from(CARD_FIREBALL)),
        "unselected 6th card must remain in hand"
    );
}

#[test]
fn midnight_meditation_then_partial_preserves_turn_start_and_stays_flipped() {
    let (mut state, mut undo) = setup_night_pvp_hex(104, None);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.players[1].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Red,
        free_rotate_available: true,
    });

    initiate_pvp_on_p1(&mut state, &mut undo);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::ActivateTactic);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 0 });
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetConfirm);

    // Pre-attendance Midnight Meditation must NOT consume Master of Chaos free rotate
    // or mark HAS_LEFT_TURN_START.
    assert!(
        state.players[1]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available
    );
    assert!(!state.players[1]
        .flags
        .contains(PlayerFlags::HAS_LEFT_TURN_START));

    // Choose Partial, pass PvP to draw, aggressor ends turn -> defender's regular turn starts.
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    pass_pvp_to_draw(&mut state, &mut undo);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let end_res = end_turn(&mut state, 0).expect("aggressor EndTurn succeeds");
    assert!(matches!(
        end_res,
        EndTurnResult::NextPlayer { next_player_idx: 1 }
    ));

    // On defender's regular turn: Midnight Meditation remains flipped (cannot be reused),
    // while Master of Chaos free rotate is still available.
    assert!(state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert!(
        state.players[1]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available
    );
    let regular_turn_actions = legal_actions(&state, &undo, 1);
    assert!(
        !regular_turn_actions.contains(&LegalAction::ActivateTactic),
        "Midnight Meditation flipped in DefenderAttendance must not be reusable on regular turn"
    );
}

#[test]
fn village_plunder_resolves_before_midnight_meditation_and_can_unlock_empty_hand() {
    let (mut state, mut undo) = setup_night_pvp_hex(105, Some(SiteType::Village));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    // Start with empty hand: Village Plunder draws 2 cards, unlocking Midnight Meditation.
    state.players[1].hand.clear();
    state.players[1].deck = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];

    initiate_pvp_on_p1(&mut state, &mut undo);
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PlunderDecision)
    ));

    // While PlunderDecision is active, ActivateTactic is omitted and direct apply is rejected.
    let plunder_actions = legal_actions(&state, &undo, 1);
    assert_eq!(
        plunder_actions,
        vec![LegalAction::PlunderSite, LegalAction::DeclinePlunder]
    );
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, epoch).is_err());
    assert!(!state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));

    // Plunder Village -> draws 2 cards -> now ActivateTactic is legal in DefenderAttendance.
    apply_ok(&mut state, &mut undo, 1, &LegalAction::PlunderSite);
    assert_eq!(state.players[1].hand.len(), 2);
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::DefenderAttendance)
    );

    let after_plunder = legal_actions(&state, &undo, 1);
    assert!(
        after_plunder.contains(&LegalAction::ActivateTactic),
        "Plundering cards into an empty hand must unlock Midnight Meditation in DefenderAttendance; got {after_plunder:?}"
    );

    apply_ok(&mut state, &mut undo, 1, &LegalAction::ActivateTactic);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 0 });
    apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetConfirm);
    assert!(state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::DefenderAttendance)
    );
}

#[test]
fn defender_attendance_rejects_ineligible_tactics_states_and_wrong_actor() {
    // 1. Already-flipped Midnight Meditation: omitted & direct apply rejected.
    let (mut state, mut undo) = setup_night_pvp_hex(110, None);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[1].flags.insert(PlayerFlags::TACTIC_FLIPPED);
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    initiate_pvp_on_p1(&mut state, &mut undo);
    assert!(!legal_actions(&state, &undo, 1).contains(&LegalAction::ActivateTactic));
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, epoch).is_err());
    assert!(!state.players[1].pending.has_active());

    // 2. Empty hand with unflipped Midnight Meditation: omitted & direct apply leaves tactic unflipped.
    let (mut state, mut undo) = setup_night_pvp_hex(111, None);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[1].hand.clear();
    initiate_pvp_on_p1(&mut state, &mut undo);
    assert!(!legal_actions(&state, &undo, 1).contains(&LegalAction::ActivateTactic));
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, epoch).is_err());
    assert!(!state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));

    // 3. Aggressor holding unflipped Midnight Meditation: omitted & direct apply rejected without flipping.
    let (mut state, mut undo) = setup_night_pvp_hex(112, None);
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_FROM_THE_DUSK));
    state.players[1].hand = vec![CardId::from(CARD_STAMINA)];
    initiate_pvp_on_p1(&mut state, &mut undo);
    assert!(legal_actions(&state, &undo, 0).is_empty());
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateTactic, epoch).is_err());
    assert!(!state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));

    // 4. Non-before-turn tactics on defender during DefenderAttendance:
    //    The Right Moment (Day), From The Dusk, and Long Night must all be omitted and rejected cleanly.
    for (tactic_id, time_of_day) in [
        (TACTIC_THE_RIGHT_MOMENT, TimeOfDay::Day),
        (TACTIC_FROM_THE_DUSK, TimeOfDay::Night),
        (TACTIC_LONG_NIGHT, TimeOfDay::Night),
    ] {
        let (mut state, mut undo) = setup_night_pvp_hex(113, None);
        state.time_of_day = time_of_day;
        state.players[1].selected_tactic = Some(TacticId::from(tactic_id));
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        state.players[1].deck.clear();
        state.players[1].discard = vec![CardId::from(CARD_RAGE), CardId::from(CARD_STAMINA)];
        initiate_pvp_on_p1(&mut state, &mut undo);

        assert!(
            !legal_actions(&state, &undo, 1).contains(&LegalAction::ActivateTactic),
            "{tactic_id} must NOT be offered during PvP DefenderAttendance"
        );
        let epoch = state.action_epoch;
        assert!(
            apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, epoch)
                .is_err(),
            "direct ActivateTactic for {tactic_id} must be rejected during PvP DefenderAttendance"
        );
        assert!(
            !state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED),
            "rejected ActivateTactic for {tactic_id} must not flip TACTIC_FLIPPED"
        );
        assert!(
            !state.players[1].tactic_state.extra_turn_pending,
            "rejected ActivateTactic for {tactic_id} must not set extra_turn_pending"
        );
        assert!(
            state.players[1].deck.is_empty(),
            "rejected ActivateTactic for {tactic_id} must not refill deck"
        );
    }

    // 5. After entering RangedSiege, Midnight Meditation is no longer legal (enumerated or direct).
    let (mut state, mut undo) = setup_night_pvp_hex(114, None);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_CONCENTRATION)];
    initiate_pvp_on_p1(&mut state, &mut undo);
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::RangedSiege)
    );
    assert!(!legal_actions(&state, &undo, 1).contains(&LegalAction::ActivateTactic));
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, epoch).is_err());
    assert!(!state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
}

#[test]
fn midnight_meditation_in_defender_attendance_preserves_hand_privacy() {
    let (mut state, mut undo) = setup_night_pvp_hex(120, None);
    let aggressor_id = state.players[0].id.clone();
    let defender_id = state.players[1].id.clone();
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_WOUND)];
    state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];

    initiate_pvp_on_p1(&mut state, &mut undo);

    let activate_events = apply_ok(&mut state, &mut undo, 1, &LegalAction::ActivateTactic);
    let select_events = apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 0 });
    let mid_opp_view = to_client_state(&state, &aggressor_id);
    assert!(mid_opp_view.players[1].hand.is_empty());
    let mid_opp_defender_json = serde_json::to_string(&mid_opp_view.players[1]).unwrap();
    for hidden_card_id in [CARD_FIREBALL, CARD_WOUND, CARD_MARCH, CARD_RAGE] {
        assert!(
            !mid_opp_defender_json.contains(hidden_card_id),
            "opponent client view during MidnightMeditation must not leak defender card {hidden_card_id}: {mid_opp_defender_json}"
        );
    }

    let confirm_events = apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetConfirm);
    for events in [&activate_events, &select_events, &confirm_events] {
        let serialized = serde_json::to_string(events).unwrap();
        for hidden_card_id in [CARD_FIREBALL, CARD_WOUND, CARD_MARCH, CARD_RAGE] {
            assert!(
                !serialized.contains(hidden_card_id),
                "public events must not leak private card {hidden_card_id}: {serialized}"
            );
        }
    }

    let post_opp_view = to_client_state(&state, &aggressor_id);
    assert!(post_opp_view.players[1].hand.is_empty());
    assert_eq!(post_opp_view.players[1].hand_count, 2);
    let post_def_view = to_client_state(&state, &defender_id);
    assert_eq!(post_def_view.players[1].hand.len(), 2);
}
