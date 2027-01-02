// Standalone audit experiment for the `nested-choice` topic:
// "Can a nested payment or discard resume the remaining effects twice or skip
// one when only one option remains?"
//
// Compares forced (1-option) vs explicit (2-option) choices across 1 and 2
// valid payments with a second queued effect, using `apply_checked_action`.

use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BOOK_OF_WISDOM, CARD_CRYSTALLIZE, CARD_DETERMINATION,
    CARD_GOLDYX_CRYSTAL_JOY, CARD_IMPROVISATION, CARD_MAGIC_TALENT, CARD_MARCH,
    CARD_MAXIMAL_EFFECT, CARD_MIND_READ, CARD_MIST_FORM, CARD_MYSTERIOUS_BOX, CARD_OFFERING,
    CARD_PURE_MAGIC, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_THREATEN, CARD_WOUND,
};
use mk_data::scenarios::{
    first_reconnaissance, first_reconnaissance_2p, SCENARIO_FIRST_RECONNAISSANCE,
    SCENARIO_FIRST_RECONNAISSANCE_2P,
};
use mk_data::skills::SKILL_TOVAK_MANA_OVERLOAD;
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::{
    action_pipeline::apply_checked_action,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{
        create_multiplayer_game, create_solo_game, create_solo_game_with_scenario,
        place_initial_tiles,
    },
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, Hero, ManaColor, ManaSourceType},
    ids::{CardId, SkillId},
    legal_action::{CardEndTurnDecision, LegalAction as A},
    pending::{ActivePending, CardManaSource, ChoiceResolution},
    scoring::ExpansionId,
    state::{GameState, InteractiveSkillPayload, ManaToken, ManaTokenSource},
};

fn checked_for(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} for p{player_idx} failed: {err:?}"));
}

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    checked_for(state, undo, 0, action);
}

fn find_checked_action_for(
    state: &GameState,
    undo: &UndoStack,
    player_idx: usize,
    pred: impl Fn(&A) -> bool,
) -> A {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    legal
        .actions
        .into_iter()
        .find(pred)
        .unwrap_or_else(|| {
            let all = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
            panic!("expected matching legal action for p{player_idx}; available: {all:?}");
        })
}

fn find_checked_action(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    find_checked_action_for(state, undo, 0, pred)
}

fn push_token_for(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn push_token(state: &mut GameState, color: ManaColor) {
    push_token_for(state, 0, color);
}

/// Set up a seeded solo Tovak game on Turn 2 where `Mana Overload` (marked `expected_color`)
/// was activated and placed in the interactive skill center on Turn 1 via checked actions.
fn setup_tovak_turn2_with_mana_overload(
    seed: u32,
    overload_color_choice_idx: usize,
    expected_color: ManaColor,
) -> (GameState, UndoStack) {
    let mut state = create_solo_game(seed, Hero::Tovak);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    // Grant Mana Overload skill (acquired via level-up in real play) and ensure a Turn 1 card.
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MANA_OVERLOAD));
    if !state.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH) {
        state.players[0].hand[0] = CardId::from(CARD_MARCH);
    }

    // Turn 1: activate Mana Overload, pick `expected_color`, play March, EndTurn.
    checked(
        &mut state,
        &mut undo,
        &A::UseSkill {
            skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        },
    );
    checked(
        &mut state,
        &mut undo,
        &A::ResolveChoice {
            choice_index: overload_color_choice_idx,
        },
    );
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert_eq!(
        state.interactive_skill_center[0].payload,
        InteractiveSkillPayload::ManaOverload {
            marked_color: expected_color
        }
    );

    let play_march = find_checked_action(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    checked(&mut state, &mut undo, &play_march);
    checked(&mut state, &mut undo, &A::EndTurn);
    assert_eq!(state.turn_number, 1, "should now be on Turn 2 (index 1)");
    assert_eq!(
        state.interactive_skill_center.len(),
        1,
        "Mana Overload must remain active in center for solo next turn"
    );

    (state, undo)
}

fn configure_offering_mist_form_turn(
    base_state: &GameState,
    base_undo: &UndoStack,
    player_idx: usize,
    extra_red_crystal: bool,
    extra_red_card: bool,
    keep_overload: bool,
) -> (GameState, UndoStack) {
    let mut s = base_state.clone();
    let u = base_undo.clone();
    if !keep_overload {
        s.interactive_skill_center.clear();
    }
    s.source.dice.clear();
    s.players[player_idx].pure_mana.clear();
    s.players[player_idx].crystals = Default::default();
    push_token_for(&mut s, player_idx, ManaColor::Red);
    if extra_red_crystal {
        s.players[player_idx].crystals.red = 1;
    }
    s.offers.spells = vec![CardId::from(CARD_OFFERING), CardId::from(CARD_MIST_FORM)];
    s.players[player_idx].hand = vec![
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_MAGIC_TALENT),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_DETERMINATION),
    ];
    if extra_red_card {
        s.players[player_idx].hand.push(CardId::from(CARD_THREATEN));
    }
    (s, u)
}

fn run_maximal_magic_talent_offering_then_mist_form_for(
    mut state: GameState,
    mut undo: UndoStack,
    player_idx: usize,
    expect_mana_source_select: bool,
    expect_discard_select: bool,
) -> GameState {
    let play_me = find_checked_action_for(&state, &undo, player_idx, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked_for(&mut state, &mut undo, player_idx, &play_me);
    assert!(matches!(
        state.players[player_idx].pending.active,
        Some(ActivePending::MaximalEffect(_))
    ));

    let mt_idx = state.players[player_idx]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_MAGIC_TALENT)
        .expect("Magic Talent in hand");
    checked_for(
        &mut state,
        &mut undo,
        player_idx,
        &A::ResolveMaximalEffect { hand_index: mt_idx },
    );

    if expect_discard_select {
        let rage_choice_idx = match &state.players[player_idx].pending.active {
            Some(ActivePending::Choice(pc)) => match &pc.resolution {
                ChoiceResolution::MagicTalentDiscardSelect {
                    eligible_hand_indices,
                } => {
                    assert_eq!(eligible_hand_indices.len(), 2);
                    eligible_hand_indices
                        .iter()
                        .position(|&hi| state.players[player_idx].hand[hi].as_str() == CARD_RAGE)
                        .expect("Rage in MagicTalentDiscardSelect")
                }
                other => panic!("expected MagicTalentDiscardSelect, got {other:?}"),
            },
            other => panic!("expected Choice(MagicTalentDiscardSelect), got {other:?}"),
        };
        checked_for(
            &mut state,
            &mut undo,
            player_idx,
            &A::ResolveChoice {
                choice_index: rage_choice_idx,
            },
        );
    }

    if expect_mana_source_select {
        let token_choice_idx = match &state.players[player_idx].pending.active {
            Some(ActivePending::Choice(pc)) => match &pc.resolution {
                ChoiceResolution::ManaSourceSelect { payments, .. } => {
                    assert_eq!(payments.len(), 2);
                    payments
                        .iter()
                        .position(|p| {
                            matches!(
                                p.colored_source(),
                                CardManaSource::Spend(info)
                                    if info.source_type == ManaSourceType::Token
                            )
                        })
                        .expect("Token payment in ManaSourceSelect")
                }
                other => panic!("expected ManaSourceSelect, got {other:?}"),
            },
            other => panic!("expected Choice(ManaSourceSelect), got {other:?}"),
        };
        checked_for(
            &mut state,
            &mut undo,
            player_idx,
            &A::ResolveChoice {
                choice_index: token_choice_idx,
            },
        );
    }

    // Offering (Basic) paused on 1st optional DiscardForCrystalSelect -> discard Stamina (Blue).
    let stamina_choice_idx = match &state.players[player_idx].pending.active {
        Some(ActivePending::Choice(pc)) => match &pc.resolution {
            ChoiceResolution::DiscardForCrystalSelect {
                eligible_card_ids,
                optional: true,
                ..
            } => {
                let card_pos = eligible_card_ids
                    .iter()
                    .position(|id| id.as_str() == CARD_STAMINA)
                    .expect("Stamina eligible for Offering discard");
                card_pos + 1 // index 0 is Skip
            }
            other => panic!("expected DiscardForCrystalSelect, got {other:?}"),
        },
        other => panic!("expected Choice(DiscardForCrystalSelect), got {other:?}"),
    };
    checked_for(
        &mut state,
        &mut undo,
        player_idx,
        &A::ResolveChoice {
            choice_index: stamina_choice_idx,
        },
    );

    // Skip 2nd and 3rd optional Offering discards.
    for _ in 0..2 {
        assert!(matches!(
            state.players[player_idx].pending.active,
            Some(ActivePending::Choice(ref pc))
                if matches!(pc.resolution, ChoiceResolution::DiscardForCrystalSelect { optional: true, .. })
        ));
        checked_for(
            &mut state,
            &mut undo,
            player_idx,
            &A::ResolveChoice { choice_index: 0 },
        );
    }

    // In the 2-discard control, Threaten (Red) and Determination (Blue) are both eligible for copy #2.
    if let Some(ActivePending::Choice(ref pc)) = state.players[player_idx].pending.active {
        if let ChoiceResolution::MagicTalentDiscardSelect {
            eligible_hand_indices,
        } = &pc.resolution
        {
            let det_pos = eligible_hand_indices
                .iter()
                .position(|&hi| state.players[player_idx].hand[hi].as_str() == CARD_DETERMINATION)
                .expect("Determination eligible in copy #2");
            checked_for(
                &mut state,
                &mut undo,
                player_idx,
                &A::ResolveChoice {
                    choice_index: det_pos,
                },
            );
        }
    }

    while let Some(ActivePending::Choice(ref pc)) = state.players[player_idx].pending.active {
        match &pc.resolution {
            ChoiceResolution::DiscardForCrystalSelect { optional: true, .. } => {
                checked_for(
                    &mut state,
                    &mut undo,
                    player_idx,
                    &A::ResolveChoice { choice_index: 0 },
                );
            }
            _ => break,
        }
    }

    state
}

#[test]
fn control_explicit_payment_and_discard_isolate_mana_overload() {
    let (base_state, base_undo) = setup_tovak_turn2_with_mana_overload(42, 0, ManaColor::Red);

    // Control 1: 2 valid Red payments -> explicit ManaSourceSelect.
    let (s_two_pay, u_two_pay) =
        configure_offering_mist_form_turn(&base_state, &base_undo, 0, true, false, true);
    let end_two_pay =
        run_maximal_magic_talent_offering_then_mist_form_for(s_two_pay, u_two_pay, 0, true, false);
    assert_eq!(end_two_pay.players[0].move_points, 4);
    assert_eq!(end_two_pay.interactive_skill_center.len(), 1);
    assert!(end_two_pay.players[0].pending.mana_overload.is_none());

    // Control 2: 2 eligible discards -> explicit MagicTalentDiscardSelect, 1 Red payment.
    let (s_two_disc, u_two_disc) =
        configure_offering_mist_form_turn(&base_state, &base_undo, 0, false, true, true);
    let end_two_disc = run_maximal_magic_talent_offering_then_mist_form_for(
        s_two_disc, u_two_disc, 0, false, true,
    );
    assert_eq!(end_two_disc.players[0].move_points, 4);
    assert_eq!(end_two_disc.interactive_skill_center.len(), 1);
    assert!(end_two_disc.players[0].pending.mana_overload.is_none());

    // Control 3: Forced 1 payment + 1 discard with NO Mana Overload in center.
    let (s_no_mo, u_no_mo) =
        configure_offering_mist_form_turn(&base_state, &base_undo, 0, false, false, false);
    let end_no_mo =
        run_maximal_magic_talent_offering_then_mist_form_for(s_no_mo, u_no_mo, 0, false, false);
    assert_eq!(end_no_mo.players[0].move_points, 4);
    assert_eq!(end_no_mo.players[0].crystals.red, 1);
    assert_eq!(end_no_mo.players[0].crystals.blue, 0);
}

#[test]
fn bug_forced_payment_magic_talent_offering_leaks_mana_overload() {
    let (base_state, base_undo) = setup_tovak_turn2_with_mana_overload(42, 0, ManaColor::Red);
    let (s_forced, u_forced) =
        configure_offering_mist_form_turn(&base_state, &base_undo, 0, false, false, true);
    let end_forced =
        run_maximal_magic_talent_offering_then_mist_form_for(s_forced, u_forced, 0, false, false);

    assert_eq!(
        end_forced.players[0].move_points, 4,
        "Forced 1-payment MagicTalentBasic leaked Red Mana Overload (+4) onto Blue-paid Mist Form (got Move {}, center_len {})",
        end_forced.players[0].move_points,
        end_forced.interactive_skill_center.len()
    );
    assert_eq!(
        end_forced.interactive_skill_center.len(),
        1,
        "Red Mana Overload must remain unconsumed in center after Offering (Red) + Mist Form (Blue)"
    );
}

#[test]
fn bug_forced_payment_magic_talent_mind_read_leaks_mana_overload() {
    // Choice index 3 = White in ManaOverloadColorSelect [Red, Blue, Green, White, Black].
    let (base_state, base_undo) = setup_tovak_turn2_with_mana_overload(43, 3, ManaColor::White);

    let run_branch = |extra_white_crystal: bool| {
        let mut state = base_state.clone();
        let mut undo = base_undo.clone();
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        push_token(&mut state, ManaColor::White);
        if extra_white_crystal {
            state.players[0].crystals.white = 1;
        }
        state.offers.spells = vec![CardId::from(CARD_MIND_READ), CardId::from(CARD_MIST_FORM)];
        state.players[0].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_MAGIC_TALENT),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_DETERMINATION),
        ];

        let play_me = find_checked_action(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let mt_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_MAGIC_TALENT)
            .unwrap();
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: mt_idx },
        );

        if extra_white_crystal {
            let token_choice_idx = match &state.players[0].pending.active {
                Some(ActivePending::Choice(pc)) => match &pc.resolution {
                    ChoiceResolution::ManaSourceSelect { payments, .. } => payments
                        .iter()
                        .position(|p| {
                            matches!(
                                p.colored_source(),
                                CardManaSource::Spend(info)
                                    if info.source_type == ManaSourceType::Token
                            )
                        })
                        .unwrap(),
                    other => panic!("expected ManaSourceSelect, got {other:?}"),
                },
                other => panic!("expected Choice(ManaSourceSelect), got {other:?}"),
            };
            checked(
                &mut state,
                &mut undo,
                &A::ResolveChoice {
                    choice_index: token_choice_idx,
                },
            );
        }

        let blue_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => match &pc.resolution {
                ChoiceResolution::MindReadColorSelect {
                    eligible_colors, ..
                } => eligible_colors
                    .iter()
                    .position(|&c| c == BasicManaColor::Blue)
                    .unwrap(),
                other => panic!("expected MindReadColorSelect, got {other:?}"),
            },
            other => panic!("expected Choice(MindReadColorSelect), got {other:?}"),
        };
        checked(
            &mut state,
            &mut undo,
            &A::ResolveChoice {
                choice_index: blue_idx,
            },
        );
        state
    };

    // Passing control: 2 valid White payments -> Move 4, White Overload kept.
    let explicit = run_branch(true);
    assert_eq!(explicit.players[0].move_points, 4);
    assert_eq!(explicit.interactive_skill_center.len(), 1);

    // Failing case: 1 valid White payment -> leaks White Mana Overload onto Blue Mist Form.
    let forced = run_branch(false);
    assert_eq!(
        forced.players[0].move_points, 4,
        "Forced 1-payment MagicTalentBasic (Mind Read -> Mist Form) leaked White Mana Overload (+4) onto Blue Mist Form (got Move {}, center_len {})",
        forced.players[0].move_points,
        forced.interactive_skill_center.len()
    );
    assert_eq!(forced.interactive_skill_center.len(), 1);
}

#[test]
fn bug_two_player_forced_payment_magic_talent_leaks_mana_overload() {
    // Multiplayer reproduction: Player 0 (Tovak) places Mana Overload (Red) in center on Turn 1;
    // Player 1 (Arythea) takes Turn 1 immediately after and hits the exact same forced-payment leak.
    let mut state = create_multiplayer_game(
        44,
        &[Hero::Tovak, Hero::Arythea],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    // Tactic selection order is reversed: p1 picks first, then p0 picks earlier tactic so p0 goes first.
    checked_for(
        &mut state,
        &mut undo,
        1,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    checked_for(
        &mut state,
        &mut undo,
        0,
        &A::SelectTactic {
            tactic_id: TACTIC_EARLY_BIRD.into(),
        },
    );

    // Tovak activates Mana Overload (Red), plays March, ends turn -> Arythea's turn.
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MANA_OVERLOAD));
    if !state.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH) {
        state.players[0].hand[0] = CardId::from(CARD_MARCH);
    }
    checked_for(
        &mut state,
        &mut undo,
        0,
        &A::UseSkill {
            skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        },
    );
    checked_for(&mut state, &mut undo, 0, &A::ResolveChoice { choice_index: 0 });
    let play_march = find_checked_action_for(&state, &undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    checked_for(&mut state, &mut undo, 0, &play_march);
    checked_for(&mut state, &mut undo, 0, &A::EndTurn);
    assert_eq!(state.interactive_skill_center.len(), 1);

    // Passing control for p1 (2 valid Red payments): Move 4, Tovak's Red Overload stays in center.
    let (s_explicit, u_explicit) =
        configure_offering_mist_form_turn(&state, &undo, 1, true, false, true);
    let end_explicit =
        run_maximal_magic_talent_offering_then_mist_form_for(s_explicit, u_explicit, 1, true, false);
    assert_eq!(end_explicit.players[1].move_points, 4);
    assert_eq!(end_explicit.interactive_skill_center.len(), 1);

    // Failing case for p1 (1 valid Red payment): leaks Tovak's Red Overload onto Arythea's Blue Mist Form.
    let (s_forced, u_forced) =
        configure_offering_mist_form_turn(&state, &undo, 1, false, false, true);
    let end_forced =
        run_maximal_magic_talent_offering_then_mist_form_for(s_forced, u_forced, 1, false, false);
    assert_eq!(
        end_forced.players[1].move_points, 4,
        "2P forced 1-payment MagicTalentBasic leaked Tovak's Red Mana Overload (+4) onto Arythea's Blue-paid Mist Form (got Move {}, center_len {})",
        end_forced.players[1].move_points,
        end_forced.interactive_skill_center.len()
    );
    assert_eq!(end_forced.interactive_skill_center.len(), 1);
}

#[test]
fn control_nested_choice_clean_cards_preserve_continuations() {
    // 1. Goldyx Crystal Joy (Basic) in Lost Legion setup: 1 vs 2 valid colors + ScheduleEndTurn.
    let run_crystal_joy = |two_colors: bool| {
        let mut cfg = first_reconnaissance();
        cfg.enabled_expansions = vec![ExpansionId::LostLegion];
        let mut s = create_solo_game_with_scenario(
            101,
            Hero::Goldyx,
            cfg,
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        if !s.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
        {
            let deck_pos = s.players[0]
                .deck
                .iter()
                .position(|c| c.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
                .expect("Lost Legion Goldyx starts with Crystal Joy");
            let cj = s.players[0].deck.remove(deck_pos);
            let swapped = s.players[0].hand.remove(0);
            s.players[0].deck.push(swapped);
            s.players[0].hand.push(cj);
        }
        s.source.dice.clear();
        s.players[0].pure_mana.clear();
        s.players[0].crystals = Default::default();
        push_token(&mut s, ManaColor::Red);
        if two_colors {
            push_token(&mut s, ManaColor::Blue);
        }

        let play_cj = find_checked_action(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
        });
        checked(&mut s, &mut u, &play_cj);

        if two_colors {
            assert!(matches!(
                s.players[0].pending.active,
                Some(ActivePending::Choice(ref pc))
                    if matches!(pc.resolution, ChoiceResolution::CrystallizeConsume)
            ));
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
        } else {
            assert!(s.players[0].pending.active.is_none());
        }

        assert_eq!(s.players[0].crystals.red, 1);
        assert_eq!(s.players[0].scheduled_card_effects.len(), 1);
        checked(&mut s, &mut u, &A::EndTurn);
        assert!(matches!(
            s.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));
        checked(
            &mut s,
            &mut u,
            &A::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::Skip,
            },
        );
        assert_eq!(s.turn_number, 1);
        assert!(s.players[0].pending.active.is_none());
    };
    run_crystal_joy(false);
    run_crystal_joy(true);

    // 2. Maximal Effect (Basic) + Crystallize: 1 vs 2 colors across 3 queued copies.
    let run_me_crystallize = |two_colors: bool| {
        let mut s = create_solo_game(102, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        s.source.dice.clear();
        s.players[0].pure_mana.clear();
        s.players[0].crystals = Default::default();
        push_token(&mut s, ManaColor::Red);
        push_token(&mut s, ManaColor::Red);
        push_token(&mut s, if two_colors { ManaColor::Blue } else { ManaColor::Red });
        s.players[0].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_CRYSTALLIZE),
        ];
        let play_me = find_checked_action(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut s, &mut u, &play_me);
        checked(&mut s, &mut u, &A::ResolveMaximalEffect { hand_index: 0 });
        if two_colors {
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            assert!(s.players[0].pending.active.is_none());
            assert_eq!(s.players[0].crystals.red, 2);
            assert_eq!(s.players[0].crystals.blue, 1);
        } else {
            assert!(s.players[0].pending.active.is_none());
            assert_eq!(s.players[0].crystals.red, 3);
        }
        assert!(s.players[0].pure_mana.is_empty());
    };
    run_me_crystallize(false);
    run_me_crystallize(true);

    // 3. Maximal Effect (Basic) + Pure Magic: 1 vs 2 colors across 3 queued copies.
    let run_me_pure_magic = |two_colors: bool| {
        let mut s = create_solo_game(103, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        s.source.dice.clear();
        s.players[0].pure_mana.clear();
        s.players[0].crystals = Default::default();
        push_token(&mut s, ManaColor::Green);
        push_token(&mut s, ManaColor::Green);
        push_token(&mut s, if two_colors { ManaColor::White } else { ManaColor::Green });
        s.players[0].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_PURE_MAGIC),
        ];
        let play_me = find_checked_action(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut s, &mut u, &play_me);
        checked(&mut s, &mut u, &A::ResolveMaximalEffect { hand_index: 0 });
        if two_colors {
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            assert!(s.players[0].pending.active.is_none());
            assert_eq!(s.players[0].move_points, 8);
            assert_eq!(s.players[0].influence_points, 4);
        } else {
            assert!(s.players[0].pending.active.is_none());
            assert_eq!(s.players[0].move_points, 12);
        }
        assert!(s.players[0].pure_mana.is_empty());
    };
    run_me_pure_magic(false);
    run_me_pure_magic(true);

    // 4. Maximal Effect (Basic) + Improvisation: 1 vs 2 discardable cards across 3 queued copies.
    let run_me_improvisation = |extra_card: bool| {
        let mut s = create_solo_game(104, Hero::Arythea);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        s.players[0].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_IMPROVISATION),
            CardId::from(CARD_MARCH),
        ];
        if extra_card {
            s.players[0].hand.push(CardId::from(CARD_STAMINA));
        }
        let play_me = find_checked_action(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut s, &mut u, &play_me);
        let imp_idx = s.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_IMPROVISATION)
            .unwrap();
        checked(&mut s, &mut u, &A::ResolveMaximalEffect { hand_index: imp_idx });
        if extra_card {
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            assert!(s.players[0].pending.active.is_none());
            assert_eq!(s.players[0].move_points, 6);
            assert_eq!(s.players[0].discard.len(), 2);
        } else {
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
            assert!(s.players[0].pending.active.is_none());
            assert_eq!(s.players[0].move_points, 3);
            assert_eq!(s.players[0].discard.len(), 1);
        }
    };
    run_me_improvisation(false);
    run_me_improvisation(true);

    // 5. Maximal Effect (Basic) + Blood of Ancients: 1 vs 2 valid payments across 3 queued copies.
    let run_me_blood = |two_payments: bool| {
        let mut s = create_solo_game(105, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        s.source.dice.clear();
        s.players[0].pure_mana.clear();
        s.players[0].crystals = Default::default();
        push_token(&mut s, ManaColor::Red);
        if two_payments {
            s.players[0].crystals.red = 1;
        }
        s.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];
        s.decks.advanced_action_deck.clear();
        s.players[0].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
        ];
        let play_me = find_checked_action(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut s, &mut u, &play_me);
        checked(&mut s, &mut u, &A::ResolveMaximalEffect { hand_index: 0 });
        if two_payments {
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
        }
        assert!(s.players[0].pending.active.is_none());
        let wounds = s.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        assert_eq!(wounds, 3);
        assert!(s.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_BLOOD_OF_ANCIENTS));
        assert!(s.players[0].pure_mana.is_empty());
    };
    run_me_blood(false);
    run_me_blood(true);

    // 6. Mysterious Box revealing Book of Wisdom (Basic): 1 vs 2 matching AAs + Fame +1 continuation.
    let run_box_book = |two_offer_matches: bool| {
        let mut s = create_solo_game(106, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        s.decks.artifact_deck.insert(0, CardId::from(CARD_BOOK_OF_WISDOM));
        s.offers.advanced_actions = if two_offer_matches {
            vec![
                CardId::from(CARD_BLOOD_OF_ANCIENTS),
                CardId::from(CARD_MAXIMAL_EFFECT),
            ]
        } else {
            vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)]
        };
        s.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_RAGE)];
        let start_fame = s.players[0].fame;

        let play_box = find_checked_action(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        checked(&mut s, &mut u, &play_box);
        // Option 0 = Basic Book of Wisdom + Fame +1.
        checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
        // Throw away Rage (index 0).
        checked(&mut s, &mut u, &A::ResolveBookOfWisdom { selection_index: 0 });
        if two_offer_matches {
            assert!(matches!(
                s.players[0].pending.active,
                Some(ActivePending::BookOfWisdom(_))
            ));
            assert_eq!(s.players[0].fame, start_fame, "Fame +1 must wait until offer pick");
            checked(&mut s, &mut u, &A::ResolveBookOfWisdom { selection_index: 0 });
        }
        assert!(s.players[0].pending.active.is_none());
        assert_eq!(s.players[0].fame, start_fame + 1, "Mysterious Box must grant Fame +1 exactly once");
        assert!(s.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_BLOOD_OF_ANCIENTS));
    };
    run_box_book(false);
    run_box_book(true);
}
