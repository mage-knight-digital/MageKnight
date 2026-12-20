use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_types::enums::{Hero, ManaColor, RoundPhase, TimeOfDay};
use mk_types::ids::{CardId, SourceDieId};
use mk_types::legal_action::LegalAction;
use mk_types::rng::RngState;
use mk_types::state::{EndTurnStage, GameState, SourceDie};
use mk_data::cards::{
    CARD_CRYSTALLIZE, CARD_MANA_CLAIM, CARD_MANA_DRAW, CARD_MANA_STORM, CARD_MARCH,
    CARD_RESTORATION, CARD_STAMINA, CARD_WINGS_OF_WIND, CARD_WOUND,
};
use mk_data::skills::SKILL_ARYTHEA_POLARIZATION;

const WHITE_DIE: &str = "test_white_die";

fn setup(cards: &[&str]) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = cards.iter().map(|card| CardId::from(*card)).collect();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.source.dice.clear();
    state
}

fn source_die(id: &str, color: ManaColor) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    }
}

fn apply(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    predicate: impl Fn(&LegalAction) -> bool,
) {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let action = legal
        .actions
        .iter()
        .find(|action| predicate(action))
        .expect("expected legal action");
    apply_legal_action(state, undo, player_idx, action, legal.epoch).unwrap();
}

fn powered(state: &mut GameState, undo: &mut UndoStack, card: &str) {
    apply(state, undo, 0, |action| {
        matches!(
            action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == card
        )
    });
}

#[test]
fn mana_storm_cannot_reroll_or_reuse_its_payment_die() {
    let mut state = setup(&[CARD_MANA_STORM, CARD_WINGS_OF_WIND]);
    let mut undo = UndoStack::new();
    state
        .source
        .dice
        .push(source_die(WHITE_DIE, ManaColor::White));
    // A white result makes the prematurely returned die usable for a second cast.
    state.rng = RngState::new(
        (0..100)
            .find(|&seed| {
                let mut rng = RngState::new(seed);
                (rng.next_f64() * 6.0) as usize == 3
            })
            .unwrap(),
    );
    let before = state.rng;

    powered(&mut state, &mut undo, CARD_MANA_STORM);

    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
    assert_eq!(state.rng.counter, before.counter);
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo).actions.iter().any(|action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND)
    }));
}

const GREEN_DIE: &str = "test_green_die";
const BLUE_DIE: &str = "test_blue_die";
const RED_DIE: &str = "test_red_die";
const BLACK_DIE: &str = "test_black_die";
const OTHER_PLAYER: &str = "other_player";

#[test]
fn polarization_not_offered_when_shared_source_allowance_is_spent() {
    let mut state = setup(&[]);
    state.players[0].skills.push(SKILL_ARYTHEA_POLARIZATION.into());
    state.players[0].flags.insert(mk_types::state::PlayerFlags::USED_MANA_FROM_SOURCE);
    state.source.dice.push(source_die(BLUE_DIE, ManaColor::Blue));

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|action| matches!(
        action, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION
    )));
}

fn has_polarization(state: &GameState) -> bool {
    enumerate_legal_actions_with_undo(state, 0, &UndoStack::new()).actions.iter().any(|action| {
        matches!(action, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION)
    })
}

#[test]
fn polarization_uses_only_eligible_reserved_mana_steal_die() {
    use mk_types::state::{PlayerFlags, StoredManaDie};

    let mut state = setup(&[]);
    state.players[0].skills.push(SKILL_ARYTHEA_POLARIZATION.into());
    state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    let mut die = source_die(BLUE_DIE, ManaColor::Blue);
    die.taken_by_player_id = Some(state.players[0].id.clone());
    state.source.dice.push(die);
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(BLUE_DIE), color: ManaColor::Blue,
    });

    assert!(has_polarization(&state));
    let mut ineligible = state.clone();
    ineligible.players[0].tactic_state.mana_steal_used_this_turn = true;
    assert!(!has_polarization(&ineligible));
    ineligible = state.clone();
    ineligible.players[0].used_die_ids.push(SourceDieId::from(BLUE_DIE));
    assert!(!has_polarization(&ineligible));
    ineligible = state.clone();
    ineligible.source.dice[0].taken_by_player_id = Some(mk_types::ids::PlayerId::from(OTHER_PLAYER));
    assert!(!has_polarization(&ineligible));
    ineligible = state.clone();
    ineligible.source.dice[0].is_depleted = true;
    assert!(!has_polarization(&ineligible));

    apply(&mut state, &mut UndoStack::new(), 0, |action| {
        matches!(action, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION)
    });
    assert!(state.players[0].tactic_state.mana_steal_used_this_turn);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter().any(|id| id.as_str() == SKILL_ARYTHEA_POLARIZATION));
}

#[test]
fn polarization_no_options_does_not_consume_cooldown() {
    let mut state = setup(&[]);
    state.players[0].skills.push(SKILL_ARYTHEA_POLARIZATION.into());
    let action = LegalAction::UseSkill { skill_id: SKILL_ARYTHEA_POLARIZATION.into() };
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut UndoStack::new(), 0, &action, epoch).is_err());
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
}

#[test]
fn polarization_accepts_shared_and_extra_source_allowance() {
    use mk_types::state::PlayerFlags;

    let mut state = setup(&[CARD_MANA_DRAW]);
    state.players[0].skills.push(SKILL_ARYTHEA_POLARIZATION.into());
    state.source.dice.push(source_die(BLUE_DIE, ManaColor::Blue));
    assert!(has_polarization(&state));
    basic(&mut state, &mut UndoStack::new(), CARD_MANA_DRAW);
    state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    assert!(has_polarization(&state));
    apply(&mut state, &mut UndoStack::new(), 0, |action| {
        matches!(action, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION)
    });
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
}

#[test]
fn polarization_die_color_and_time_rules_match_activation() {
    for (time, color, offered) in [
        (TimeOfDay::Day, ManaColor::Gold, false),
        (TimeOfDay::Night, ManaColor::Black, false),
        (TimeOfDay::Day, ManaColor::Black, true),
        (TimeOfDay::Night, ManaColor::Gold, true),
    ] {
        let mut state = setup(&[]);
        state.time_of_day = time;
        state.players[0].skills.push(SKILL_ARYTHEA_POLARIZATION.into());
        state.source.dice.push(source_die(BLACK_DIE, color));
        assert_eq!(has_polarization(&state), offered, "{time:?} {color:?}");
        if offered {
            apply(&mut state, &mut UndoStack::new(), 0, |action| {
                matches!(action, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION)
            });
        }
    }
}

#[test]
fn polarization_depleted_black_day_and_gold_night_source_dice() {
    for (time, color, offered) in [
        (TimeOfDay::Day, ManaColor::Gold, false),
        (TimeOfDay::Night, ManaColor::Black, false),
        (TimeOfDay::Day, ManaColor::Black, true),
        (TimeOfDay::Night, ManaColor::Gold, true),
    ] {
        let mut state = setup(&[]);
        state.time_of_day = time;
        state.players[0].skills.push(SKILL_ARYTHEA_POLARIZATION.into());
        let mut die = source_die(BLACK_DIE, color);
        die.is_depleted = true;
        state.source.dice.push(die);
        assert_eq!(has_polarization(&state), offered, "{time:?} depleted {color:?}");
        if offered {
            apply(&mut state, &mut UndoStack::new(), 0, |action| {
                matches!(action, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION)
            });
        }
    }
}

fn basic(state: &mut GameState, undo: &mut UndoStack, card: &str) {
    apply(state, undo, 0, |action| {
        matches!(
            action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == card
        )
    });
}

#[test]
fn mana_draw_allows_two_shared_spends_across_action_cards_and_spells() {
    let mut state = setup(&[CARD_MANA_DRAW, CARD_MARCH, CARD_STAMINA, CARD_WINGS_OF_WIND]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(GREEN_DIE, ManaColor::Green),
        source_die(BLUE_DIE, ManaColor::Blue),
        source_die(WHITE_DIE, ManaColor::White),
    ];

    basic(&mut state, &mut undo, CARD_MANA_DRAW);
    powered(&mut state, &mut undo, CARD_MARCH);
    powered(&mut state, &mut undo, CARD_STAMINA);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(GREEN_DIE), SourceDieId::from(BLUE_DIE)]
    );
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo).actions.iter().any(|action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND)
    }));

    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::Undo)
    });
    basic(&mut state, &mut undo, CARD_WINGS_OF_WIND);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(GREEN_DIE), SourceDieId::from(WHITE_DIE)]
    );
}

#[test]
fn crystallize_uses_the_same_extra_die_allowance() {
    let mut state = setup(&[CARD_MANA_DRAW, CARD_MARCH, CARD_CRYSTALLIZE, CARD_STAMINA]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(GREEN_DIE, ManaColor::Green),
        source_die(RED_DIE, ManaColor::Red),
    ];

    basic(&mut state, &mut undo, CARD_MANA_DRAW);
    powered(&mut state, &mut undo, CARD_MARCH);
    basic(&mut state, &mut undo, CARD_CRYSTALLIZE);
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(GREEN_DIE), SourceDieId::from(RED_DIE)]
    );
}

#[test]
fn reserved_mana_steal_die_is_additional_and_returns_after_use_in_multiplayer() {
    use mk_engine::setup::create_two_player_game;
    use mk_types::state::StoredManaDie;

    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    let player_id = state.players[0].id.clone();
    let mut reserved = source_die(GREEN_DIE, ManaColor::Green);
    reserved.taken_by_player_id = Some(player_id.clone());
    state.source.dice = vec![source_die(BLUE_DIE, ManaColor::Blue), reserved];
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(GREEN_DIE),
        color: ManaColor::Green,
    });
    let mut undo = UndoStack::new();

    powered(&mut state, &mut undo, CARD_STAMINA);
    powered(&mut state, &mut undo, CARD_MARCH);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(BLUE_DIE)]
    );
    assert!(state.players[0].tactic_state.mana_steal_used_this_turn);
    let before = state.rng.counter;
    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::EndTurn)
    });
    assert_eq!(
        state.rng.counter - before,
        2,
        "each spent die is rerolled once"
    );
    assert!(state
        .source
        .dice
        .iter()
        .all(|die| die.taken_by_player_id.is_none()));
    assert!(state.players[0].tactic_state.stored_mana_die.is_none());
}

#[test]
fn normal_end_turn_rerolls_spent_dice_but_returns_mana_draw_on_its_chosen_face() {
    use mk_types::state::{ManaToken, ManaTokenSource};

    let mut state = setup(&[CARD_MANA_DRAW, CARD_MARCH]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(BLUE_DIE, ManaColor::Blue),
        source_die(GREEN_DIE, ManaColor::Green),
    ];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    powered(&mut state, &mut undo, CARD_MANA_DRAW);
    // Take the blue die, then set it to red.
    for _ in 0..2 {
        apply(&mut state, &mut undo, 0, |action| {
            matches!(action, LegalAction::ResolveChoice { choice_index: 0 })
        });
    }
    powered(&mut state, &mut undo, CARD_MARCH);
    let before = state.rng.counter;
    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::EndTurn)
    });
    assert_eq!(
        state.rng.counter - before,
        1,
        "reroll the spent die and keep Mana Draw's face"
    );
    assert_eq!(state.source.dice[0].color, ManaColor::Red);
    assert!(state
        .source
        .dice
        .iter()
        .all(|die| die.taken_by_player_id.is_none()));
}

#[test]
fn stale_spell_payment_keeps_both_sources_and_the_pending_choice() {
    use mk_types::state::{ManaToken, ManaTokenSource};

    let mut state = setup(&[CARD_RESTORATION, CARD_WOUND]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].crystals.green = 1;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state
        .source
        .dice
        .push(source_die(BLACK_DIE, ManaColor::Black));
    let mut undo = UndoStack::new();
    powered(&mut state, &mut undo, CARD_RESTORATION);

    // Simulate a saved prompt whose shared-die option has become unavailable.
    state.source.dice[0].taken_by_player_id = Some(state.players[0].id.clone());
    let before = serde_json::to_value(&state.players[0].pending.active).unwrap();
    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    );

    assert!(result.is_err());
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(
        serde_json::to_value(&state.players[0].pending.active).unwrap(),
        before
    );
}

#[test]
fn mana_storm_leaves_held_dice_alone_and_rerolls_depleted_source_dice() {
    use mk_types::state::{ManaToken, ManaTokenSource};

    let mut state = setup(&[CARD_MANA_STORM]);
    let mut undo = UndoStack::new();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let held = source_die(RED_DIE, ManaColor::Red);
    state.players[0].used_die_ids.push(held.id.clone());
    let mut depleted = source_die(BLACK_DIE, ManaColor::Black);
    depleted.is_depleted = true;
    state.source.dice = vec![held, depleted];
    let before = state.rng.counter;

    powered(&mut state, &mut undo, CARD_MANA_STORM);

    assert_eq!(state.rng.counter - before, 1);
    assert_eq!(state.source.dice[0].color, ManaColor::Red);
}

#[test]
fn source_opening_does_not_reroll_its_die_again_at_turn_end() {
    use mk_types::pending::ActivePending;

    for reroll in [false, true] {
        let mut state = setup(&[CARD_MARCH]);
        let mut undo = UndoStack::new();
        state
            .source
            .dice
            .push(source_die(GREEN_DIE, ManaColor::Green));
        powered(&mut state, &mut undo, CARD_MARCH);
        state.players[0].end_turn_step = EndTurnStage::PrepareLevelUps;
        state.players[0].pending.active = Some(ActivePending::SourceOpeningReroll {
            die_id: SourceDieId::from(GREEN_DIE),
        });

        let before = state.rng.counter;
        apply(
            &mut state,
            &mut undo,
            0,
            |action| matches!(action, LegalAction::ResolveSourceOpeningReroll { reroll: choice } if *choice == reroll),
        );
        assert_eq!(state.rng.counter - before, u32::from(reroll));
        assert!(state.source.dice[0].taken_by_player_id.is_none());
        if !reroll {
            assert_eq!(state.source.dice[0].color, ManaColor::Green);
        }
    }
}

#[test]
fn end_turn_returns_dice_before_pausing_for_level_up_rewards() {
    use mk_types::pending::ActivePending;

    let mut state = setup(&[CARD_MARCH]);
    let mut undo = UndoStack::new();
    state.players[0].fame = 3;
    state
        .source
        .dice
        .push(source_die(GREEN_DIE, ManaColor::Green));
    powered(&mut state, &mut undo, CARD_MARCH);

    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::EndTurn)
    });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(_))
    ));
    assert!(state.source.dice[0].taken_by_player_id.is_none());
    assert!(state.players[0].used_die_ids.is_empty());

    let rng_after_return = state.rng.counter;
    let color_after_return = state.source.dice[0].color;
    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. })
    });
    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });
    assert_eq!(state.rng.counter, rng_after_return);
    assert_eq!(state.source.dice[0].color, color_after_return);
    assert!(state.source.dice[0].taken_by_player_id.is_none());
}

#[test]
fn mana_claim_die_remains_out_of_the_source_after_the_turn() {
    use mk_types::state::{ManaToken, ManaTokenSource};

    let mut state = setup(&[CARD_MANA_CLAIM]);
    let mut undo = UndoStack::new();
    state.source.dice.push(source_die(RED_DIE, ManaColor::Red));
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    basic(&mut state, &mut undo, CARD_MANA_CLAIM);
    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::ResolveChoice { choice_index: 0 })
    });
    assert!(state.players[0].used_die_ids.is_empty());
    apply(&mut state, &mut undo, 0, |action| {
        matches!(action, LegalAction::EndTurn)
    });
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
}
