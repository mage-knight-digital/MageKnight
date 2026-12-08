//! Choice labels must describe the action with the same original index everywhere.
use mk_engine::{
    action_pipeline::apply_legal_action,
    client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_two_player_game},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, ManaColor, RoundPhase, UnitState},
    events::GameEvent,
    ids::{CardId, SkillId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    pending::{ActivePending, ChoiceResolution, PendingChoice},
    state::{GameState, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit},
};

const SOURCE_OPENING: &str = "goldyx_source_opening";
const WINGS_OF_WIND: &str = "wings_of_wind";
const MAGIC_FAMILIARS: &str = "magic_familiars";
const FAMILIARS_INSTANCE: &str = "test_familiars";

fn assert_choice_agrees(state: &GameState, index: usize, expected: &str) -> GameState {
    let mut state = state.clone();
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice {
        choice_index: index,
    };
    assert!(legal.actions.contains(&action), "expected {action:?}");
    let client = to_client_state(&state, &state.players[0].id);
    let options = &client.players[0].pending.as_ref().unwrap().options;
    assert_eq!(options[index], expected);
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let description = result.events.iter().find_map(|event| match event {
        GameEvent::ChoiceResolved {
            choice_index,
            chosen_description,
            ..
        } if *choice_index == index => chosen_description.as_deref(),
        _ => None,
    });
    assert_eq!(description, Some(expected));
    state
}

#[test]
fn source_opening_skip_and_die_keep_their_original_indices_and_are_private() {
    let mut state = create_two_player_game(42, Hero::Goldyx, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].skills.push(SkillId::from(SOURCE_OPENING));
    let mut undo = UndoStack::new();
    let action = LegalAction::UseSkill {
        skill_id: SkillId::from(SOURCE_OPENING),
    };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&action));
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
        panic!("expected Source Opening choice");
    };
    let ChoiceResolution::SourceOpeningDieSelect { die_ids } = &choice.resolution else {
        panic!("expected Source Opening die selection");
    };
    assert!(die_ids.len() >= 2, "fixture must offer multiple dice");
    // ResolveChoice(1) must select the first eligible die, not an adjacent
    // eligible die or any other source die.
    let selected_die_id = die_ids[0].clone();
    let selected_before = state
        .source
        .dice
        .iter()
        .find(|die| die.id == selected_die_id)
        .unwrap()
        .clone();
    let skipped = assert_choice_agrees(&state, 0, "Skip");
    let rerolled = assert_choice_agrees(
        &state,
        1,
        &format!("Reroll {:?} die", selected_before.color),
    );
    assert!(skipped.source_opening_center.is_some());
    assert_eq!(skipped.rng.counter, state.rng.counter);
    assert_eq!(skipped.source.dice, state.source.dice);
    assert!(rerolled.rng.counter > state.rng.counter);
    let selected_after = rerolled
        .source
        .dice
        .iter()
        .find(|die| die.id == selected_die_id)
        .unwrap();
    assert_eq!(selected_after.id, die_ids[0]);
    // Seed 42 rolls a different face, so selecting the wrong die cannot
    // accidentally pass this check because a reroll repeated its old face.
    assert_ne!(selected_after.color, selected_before.color);
    assert_eq!(selected_after.color, ManaColor::Green);
    for die_before in &state.source.dice {
        if die_before.id != selected_die_id {
            let die_after = rerolled
                .source
                .dice
                .iter()
                .find(|die| die.id == die_before.id)
                .unwrap();
            assert_eq!(die_after, die_before, "other source die was changed");
        }
    }
    let opponent = to_client_state(&state, &state.players[1].id);
    assert!(opponent.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());
}

#[test]
fn spell_payment_choice_describes_selected_source() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(WINGS_OF_WIND)];
    state.source.dice.clear();
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.players[0].crystals.white = 1;
    let mut undo = UndoStack::new();
    let action = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(WINGS_OF_WIND),
    };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&action));
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
        panic!("expected payment choice");
    };
    let ChoiceResolution::ManaSourceSelect { payments, .. } = &choice.resolution else {
        panic!("expected mana source selection");
    };
    assert_eq!(payments.len(), 2);
    let token_paid = assert_choice_agrees(&state, 0, &payments[0].describe());
    let crystal_paid = assert_choice_agrees(&state, 1, &payments[1].describe());
    assert!(token_paid.players[0].pure_mana.is_empty());
    assert_eq!(token_paid.players[0].crystals.white, 1);
    assert_eq!(crystal_paid.players[0].pure_mana.len(), 1);
    assert_eq!(crystal_paid.players[0].crystals.white, 0);
}

#[test]
fn unit_ability_choice_describes_the_actual_selected_effect() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(FAMILIARS_INSTANCE),
        unit_id: UnitId::from(MAGIC_FAMILIARS),
        level: mk_data::units::get_unit(MAGIC_FAMILIARS).unwrap().level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal
        .actions
        .iter()
        .find(|action| {
            matches!(action,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
                    if unit_instance_id.as_str() == FAMILIARS_INSTANCE
            )
        })
        .expect("expected Magic Familiars choice ability")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let moved = assert_choice_agrees(&state, 0, "Move 3");
    let influenced = assert_choice_agrees(&state, 1, "Influence 3");
    assert_eq!(moved.players[0].move_points, 3);
    assert_eq!(influenced.players[0].influence_points, 3);
}

#[test]
fn filtered_choice_keeps_original_index_and_all_filtered_fallback() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainInfluence { amount: 3 },
        ],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!legal
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    let resolved = assert_choice_agrees(&state, 1, "Influence 3");
    assert_eq!(resolved.players[0].influence_points, 3);

    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_mut() else {
        unreachable!();
    };
    choice.options.pop();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(legal
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    let resolved = assert_choice_agrees(&state, 0, "Move 2");
    assert_eq!(resolved.players[0].move_points, 2);
}

#[test]
fn tactic_payloads_survive_projection_and_remain_private() {
    use mk_types::pending::PendingTacticDecision;

    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::LongNight { draw_limit: 3 },
    ));
    let owner = to_client_state(&state, &state.players[0].id);
    assert_eq!(owner.players[0].pending.as_ref().unwrap().options, ["3"]);
    let opponent = to_client_state(&state, &state.players[1].id);
    assert!(opponent.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());

    state.players[0].tactic_state.sparing_power_stored =
        vec![CardId::from(WINGS_OF_WIND), CardId::from(WINGS_OF_WIND)];
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::SparingPower,
    ));
    let owner = to_client_state(&state, &state.players[0].id);
    assert_eq!(owner.players[0].pending.as_ref().unwrap().options, ["2"]);
    let opponent = to_client_state(&state, &state.players[1].id);
    assert!(opponent.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());
}

#[test]
fn scout_choice_labels_identify_public_targets_without_revealing_enemies() {
    use mk_types::{enums::EnemyColor, hex::HexCoord, pending::UnitAbilityChoiceOption};

    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
        unit_instance_id: UnitInstanceId::from(FAMILIARS_INSTANCE),
        options: vec![
            UnitAbilityChoiceOption::ScoutPeekHex {
                coord: HexCoord::new(1, -2),
                enemy_index: 0,
                fame_bonus: 0,
            },
            UnitAbilityChoiceOption::ScoutPeekHex {
                coord: HexCoord::new(1, -2),
                enemy_index: 1,
                fame_bonus: 0,
            },
            UnitAbilityChoiceOption::ScoutPeekPile {
                color: EnemyColor::Green,
                fame_bonus: 0,
            },
            UnitAbilityChoiceOption::ScoutPeekPile {
                color: EnemyColor::Red,
                fame_bonus: 0,
            },
        ],
        wound_self: false,
        remaining_choices: 0,
    });
    let view = to_client_state(&state, &state.players[0].id);
    let options = &view.players[0].pending.as_ref().unwrap().options;
    assert_eq!(
        options,
        &[
            "Scout enemy 1 at (1, -2)",
            "Scout enemy 2 at (1, -2)",
            "Scout Green draw pile",
            "Scout Red draw pile"
        ]
    );
}

#[test]
fn forked_lightning_hides_summoner_name_without_changing_choice_indexes() {
    use mk_types::ids::EnemyTokenId;
    const ENEMY_ONE: &str = "prowlers_1";
    const ENEMY_TWO: &str = "prowlers_2";

    let mut state = create_solo_game(42, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    mk_engine::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(ENEMY_ONE), EnemyTokenId::from(ENEMY_TWO)],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let combat = state.combat.as_mut().unwrap();
    let hidden_id = combat.enemies[0].instance_id.clone();
    let visible_id = combat.enemies[1].instance_id.clone();
    combat.enemies[0].is_summoner_hidden = true;
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 3],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::ForkedLightningTarget {
            remaining: 2,
            already_targeted: vec![],
        },
    }));
    let view = to_client_state(&state, &state.players[0].id);
    let options = &view.players[0].pending.as_ref().unwrap().options;
    assert_eq!(options[0], "Target hidden enemy");
    assert_eq!(options[2], "Done");
    assert_ne!(options[1], options[0]);
    let targeted = assert_choice_agrees(&state, 1, &options[1]);
    let combat = targeted.combat.as_ref().unwrap();
    assert_eq!(
        combat
            .per_enemy_attack
            .get(visible_id.as_str())
            .unwrap()
            .ranged,
        1
    );
    assert!(!combat.per_enemy_attack.contains_key(hidden_id.as_str()));
}

#[test]
fn discard_choice_uses_card_display_name() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(WINGS_OF_WIND)];
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::DiscardThenContinue {
            eligible_indices: vec![0],
        },
    }));
    let name = mk_data::cards::get_card(WINGS_OF_WIND).unwrap().name;
    let owner = to_client_state(&state, &state.players[0].id);
    assert_eq!(
        owner.players[0].pending.as_ref().unwrap().options[0],
        format!("Discard {name}")
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        legal.epoch,
    )
    .unwrap();
    assert!(result.events.iter().any(|event| matches!(event, GameEvent::ChoiceResolved { chosen_description: Some(description), .. } if description == "Discard a card")));
    assert!(state.players[0].hand.is_empty());
}
