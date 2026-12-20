use super::*;
use crate::choice_description::{describe_pending, pending_label_for_viewer};
use crate::client_state::{to_client_state, PENDING_KIND_CONTROL_OVER_OFFERS};
use crate::end_turn::{end_round_with_offer_choices, end_turn, EndTurnResult};
use crate::setup::create_solo_game;
use mk_data::cards::{
    CARD_BLOOD_RAGE, CARD_CHIVALRY, CARD_FIREBALL, CARD_FLAME_WALL, CARD_ICE_BOLT, CARD_MANA_BOLT,
    CARD_MANA_STORM, CARD_PURE_MAGIC, CARD_REFRESHING_WALK, CARD_SWIFTNESS, CARD_TREMOR,
};
use mk_data::units::UNIT_MAGIC_FAMILIARS;
use mk_types::enums::{Hero, ManaColor, RoundPhase, TimeOfDay};
use mk_types::ids::CardId;
use mk_types::pending::ActivePending;
use mk_types::state::{ManaToken, ManaTokenSource};

fn make_control_offers_solo_game() -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.scenario_config.control_over_offers = true;
    state.scenario_config.total_rounds = 6;
    state.round = 1;
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].selected_tactic = Some(TacticId::from("early_bird"));
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].deck.clear();
    state.players[0].hand = vec![CardId::from(CARD_CHIVALRY)];
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    state
}

fn setup_known_offers(state: &mut GameState) {
    state.offers.advanced_actions = vec![
        CardId::from(CARD_REFRESHING_WALK), // [0] top (kept)
        CardId::from(CARD_BLOOD_RAGE),      // [1] middle
        CardId::from(CARD_CHIVALRY),        // [2] bottom
    ];
    state.decks.advanced_action_deck = vec![
        CardId::from(CARD_SWIFTNESS), // [0] next draw D
        CardId::from(CARD_PURE_MAGIC), // [1] second draw E
    ];
    state.offers.spells = vec![
        CardId::from(CARD_ICE_BOLT),          // [0] top (kept, blue)
        CardId::from(CARD_MANA_BOLT),         // [1] middle (blue/red — check color)
        CardId::from(CARD_FIREBALL),          // [2] bottom (red)
    ];
    state.decks.spell_deck = vec![
        CardId::from(CARD_TREMOR),     // [0] next draw D
        CardId::from(CARD_MANA_STORM), // [1] second draw E
        CardId::from(CARD_FLAME_WALL), // [2] remaining F
    ];
    state.offers.monastery_advanced_actions.clear();
}

#[test]
fn end_round_dummy_false_false_fixes_aa_double_pop() {
    let mut state = make_control_offers_solo_game();
    setup_known_offers(&mut state);
    assert!(state.dummy_player.is_some());
    let dummy = state.dummy_player.as_mut().unwrap();
    dummy.deck.clear();
    dummy.discard.clear();
    dummy.crystals.clear();

    end_round_with_offer_choices(&mut state, false, false);

    assert_eq!(state.offers.advanced_actions.len(), 3);
    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_REFRESHING_WALK),
            CardId::from(CARD_BLOOD_RAGE),
        ]
    );
    assert_eq!(
        state.decks.advanced_action_deck,
        vec![CardId::from(CARD_PURE_MAGIC)]
    );
    let dummy = state.dummy_player.as_ref().unwrap();
    // `reset_dummy_for_new_round` shuffles dummy's discard back into its deck.
    assert!(dummy.deck.contains(&CardId::from(CARD_CHIVALRY)));
    assert!(!state.decks.advanced_action_deck.contains(&CardId::from(CARD_CHIVALRY)));
}

#[test]
fn end_round_dummy_true_true_sends_middle_to_deck_not_dummy() {
    let mut state = make_control_offers_solo_game();
    setup_known_offers(&mut state);
    let dummy = state.dummy_player.as_mut().unwrap();
    dummy.deck.clear();
    dummy.discard.clear();
    dummy.crystals.clear();

    // Ensure spell colors are distinct between middle (White) and bottom (Red).
    let middle_spell = mk_data::cards::CARD_CALL_TO_ARMS; // Blue or let's pick known colors
    state.offers.spells[1] = CardId::from(middle_spell);
    let bottom_spell = CARD_FIREBALL;
    state.offers.spells[2] = CardId::from(bottom_spell);
    let expected_bottom_color = mk_data::cards::get_spell_color(bottom_spell).unwrap();
    let middle_color = mk_data::cards::get_spell_color(middle_spell).unwrap();
    assert_ne!(middle_color, expected_bottom_color);

    end_round_with_offer_choices(&mut state, true, true);

    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_PURE_MAGIC),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_REFRESHING_WALK),
        ]
    );
    assert_eq!(
        state.decks.advanced_action_deck,
        vec![CardId::from(CARD_BLOOD_RAGE)]
    );
    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_MANA_STORM),
            CardId::from(CARD_TREMOR),
            CardId::from(CARD_ICE_BOLT),
        ]
    );
    assert_eq!(
        state.decks.spell_deck,
        vec![
            CardId::from(CARD_FLAME_WALL),
            CardId::from(bottom_spell),
            CardId::from(middle_spell),
        ]
    );

    let dummy = state.dummy_player.as_ref().unwrap();
    // `reset_dummy_for_new_round` shuffles dummy's discard back into its deck.
    assert!(dummy.deck.contains(&CardId::from(CARD_CHIVALRY)));
    assert!(!dummy.deck.contains(&CardId::from(CARD_BLOOD_RAGE)));
    assert_eq!(
        dummy.crystals.get(&expected_bottom_color).copied().unwrap_or(0),
        1
    );
    assert_eq!(dummy.crystals.get(&middle_color).copied().unwrap_or(0), 0);
}

#[test]
fn end_round_solo_without_dummy_supports_middle_removal() {
    let mut state = make_control_offers_solo_game();
    state.dummy_player = None;
    setup_known_offers(&mut state);

    end_round_with_offer_choices(&mut state, true, true);

    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_PURE_MAGIC),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_REFRESHING_WALK),
        ]
    );
    assert_eq!(
        state.decks.advanced_action_deck,
        vec![CardId::from(CARD_CHIVALRY), CardId::from(CARD_BLOOD_RAGE)]
    );
    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_MANA_STORM),
            CardId::from(CARD_TREMOR),
            CardId::from(CARD_ICE_BOLT),
        ]
    );
}

#[test]
fn final_round_and_final_turns_never_prompt() {
    let mut state = make_control_offers_solo_game();
    setup_known_offers(&mut state);
    state.round = state.scenario_config.total_rounds;
    let res = end_turn(&mut state, 0).unwrap();
    assert!(matches!(res, EndTurnResult::GameEnded));
    assert!(state.game_ended);
    assert!(state.players[0].pending.active.is_none());

    let mut state2 = make_control_offers_solo_game();
    setup_known_offers(&mut state2);
    state2.round = 2;
    state2.scenario_end_triggered = true;
    state2.final_turns_remaining = Some(1);
    let res2 = end_turn(&mut state2, 0).unwrap();
    assert!(matches!(res2, EndTurnResult::GameEnded));
    assert!(state2.game_ended);
    assert!(state2.players[0].pending.active.is_none());
}

#[test]
fn partial_offer_filters_legal_actions_and_rejects_invalid_selection() {
    let mut state = make_control_offers_solo_game();
    setup_known_offers(&mut state);
    state.offers.spells.pop(); // 2 spells left; 3 AAs remain
    let mut undo = UndoStack::new();

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ControlOverOffers {
            can_remove_middle_aa: true,
            can_remove_middle_spell: false,
        })
    ));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal.actions,
        vec![
            LegalAction::ResolveControlOverOffers {
                remove_middle_aa: false,
                remove_middle_spell: false,
            },
            LegalAction::ResolveControlOverOffers {
                remove_middle_aa: true,
                remove_middle_spell: false,
            },
        ]
    );

    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveControlOverOffers {
            remove_middle_aa: false,
            remove_middle_spell: true,
        },
        legal.epoch,
    );
    assert!(err.is_err());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ControlOverOffers {
            can_remove_middle_aa: true,
            can_remove_middle_spell: false,
        })
    ));

    // When both offers have < 3 cards, finish_round skips prompting entirely.
    let mut both_partial = make_control_offers_solo_game();
    setup_known_offers(&mut both_partial);
    both_partial.offers.advanced_actions.pop();
    both_partial.offers.spells.pop();
    let res = end_turn(&mut both_partial, 0).unwrap();
    assert!(matches!(res, EndTurnResult::RoundEnded { new_round: 2, .. }));
    assert!(both_partial.players[0].pending.active.is_none());
}

#[test]
fn forfeit_turn_enters_control_over_offers_without_undo_or_forfeit_leak() {
    let mut state = make_control_offers_solo_game();
    setup_known_offers(&mut state);
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.end_of_round_announced_by = None;
    let mut undo = UndoStack::new();
    undo.save(&state); // prior reversible snapshot before ForfeitTurn
    assert!(undo.can_undo());

    let legal_before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_before.actions.contains(&LegalAction::ForfeitTurn));
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, legal_before.epoch)
        .unwrap();

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ControlOverOffers {
            can_remove_middle_aa: true,
            can_remove_middle_spell: true,
        })
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(legal.actions.len(), 4);
    assert!(!legal.actions.contains(&LegalAction::ForfeitTurn));
    assert!(!legal.actions.contains(&LegalAction::Undo));

    let client = to_client_state(&state, &state.players[0].id);
    let pending = client.players[0].pending.as_ref().unwrap();
    assert_eq!(pending.kind, PENDING_KIND_CONTROL_OVER_OFFERS);
    assert_eq!(
        pending_label_for_viewer(state.players[0].pending.active.as_ref().unwrap(), true),
        "Control Over the Offers"
    );
    let desc = describe_pending(state.players[0].pending.active.as_ref().unwrap(), &state.players[0], &state);
    let option_labels: Vec<&str> = desc.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(
        option_labels,
        vec![
            "Bottom cards only",
            "Also remove middle Advanced Action",
            "Also remove middle Spell",
            "Also remove middle from both offers",
        ]
    );
}

#[test]
fn resolving_control_over_offers_preserves_magic_familiars_unit_maintenance() {
    let mut state = make_control_offers_solo_game();
    setup_known_offers(&mut state);
    let mut unit = make_unit("fam_1", UNIT_MAGIC_FAMILIARS, 2, false);
    unit.mana_token = Some(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Die,
        cannot_power_spells: false,
    });
    state.players[0].units.push(unit);
    let mut undo = UndoStack::new();

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ControlOverOffers { .. })
    ));

    let res = apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ResolveControlOverOffers {
                remove_middle_aa: true,
                remove_middle_spell: false,
            }
        )
    });
    assert!(!res.game_ended);
    assert_eq!(state.round, 2);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitMaintenance(_))
    ));
    assert!(!undo.can_undo());
    // Event sequence includes RoundEnded and TurnStarted.
    assert!(res.events.iter().any(|e| matches!(e, mk_types::events::GameEvent::RoundEnded { round: 1 })));
    assert!(res.events.iter().any(|e| matches!(e, mk_types::events::GameEvent::TurnStarted { round: 2, .. })));
}

#[test]
fn multiplayer_never_prompts_control_over_offers() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.scenario_config.control_over_offers = true;
    state.round_phase = RoundPhase::PlayerTurns;
    state.end_of_round_announced_by = Some(state.players[1].id.clone());
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from("early_bird"));
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    setup_known_offers(&mut state);

    let res = end_turn(&mut state, 0).unwrap();
    assert!(matches!(res, EndTurnResult::RoundEnded { new_round: 2, .. }));
    assert!(state.players[0].pending.active.is_none());
}
