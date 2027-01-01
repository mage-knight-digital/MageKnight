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
use mk_data::cards::{
    CARD_BRAEVALAR_DRUIDIC_PATHS, CARD_CHARM, CARD_CIRCLET_OF_PROFICIENCY, CARD_MARCH,
    CARD_RESTORATION, CARD_MIND_READ, CARD_SWIFTNESS, CARD_TOME_OF_ALL_SPELLS, CARD_WINGS_OF_WIND,
    CARD_WOUND,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_PROWLERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_NEGOTIATION, SKILL_ARYTHEA_DARK_PATHS, SKILL_ARYTHEA_POLARIZATION,
    SKILL_GOLDYX_FLIGHT, SKILL_GOLDYX_RED_CRYSTAL_CRAFT, SKILL_GOLDYX_SOURCE_OPENING,
    SKILL_KRANG_MANA_ENHANCEMENT, SKILL_NOROWAS_BONDS_OF_LOYALTY, SKILL_TOVAK_SHIELD_MASTERY,
    SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_data::units::{UNIT_MAGIC_FAMILIARS, UNIT_UTEM_GUARDSMEN};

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
    state.players[0].skills.push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    let mut undo = UndoStack::new();
    let action = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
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
    assert!(skipped.interactive_skill_center.iter().any(|p| {
        p.skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING
            && p.owner_id == skipped.players[0].id
            && p.payload == mk_types::state::InteractiveSkillPayload::SourceOpening
    }));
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
fn source_opening_die_choice_labels_agree_and_are_private() {
    use mk_types::{
        enums::BasicManaColor,
        ids::SourceDieId,
        pending::SourceOpeningDieOption,
        state::SourceDie,
    };
    const DIE_GREEN: &str = "die_green";
    const DIE_BLUE: &str = "die_blue";

    let mut state = create_two_player_game(42, Hero::Goldyx, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let owner_id = state.players[1].id.clone();
    let returner_id = state.players[0].id.clone();
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_GREEN),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: Some(returner_id.clone()),
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: Some(returner_id),
        },
    ];
    state.players[0].used_die_ids = vec![
        SourceDieId::from(DIE_GREEN),
        SourceDieId::from(DIE_BLUE),
    ];
    state.players[0].pending.active = Some(ActivePending::SourceOpeningDieChoice {
        owner_id,
        options: [
            SourceOpeningDieOption {
                die_id: SourceDieId::from(DIE_GREEN),
                color: BasicManaColor::Green,
            },
            SourceOpeningDieOption {
                die_id: SourceDieId::from(DIE_BLUE),
                color: BasicManaColor::Blue,
            },
        ]
        .into_iter()
        .collect(),
    });

    let green_before = state.players[1].crystals.green;
    let blue_before = state.players[1].crystals.blue;

    let chose_green = assert_choice_agrees(&state, 0, "Green Source die");
    assert_eq!(chose_green.players[1].crystals.green, green_before + 1);
    assert!(matches!(
        chose_green.players[0].pending.active,
        Some(ActivePending::SourceOpeningReroll { ref die_id }) if die_id.as_str() == DIE_GREEN
    ));

    let chose_blue = assert_choice_agrees(&state, 1, "Blue Source die");
    assert_eq!(chose_blue.players[1].crystals.blue, blue_before + 1);
    assert!(matches!(
        chose_blue.players[0].pending.active,
        Some(ActivePending::SourceOpeningReroll { ref die_id }) if die_id.as_str() == DIE_BLUE
    ));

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
    state.players[0].hand = vec![CardId::from(CARD_WINGS_OF_WIND)];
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
        card_id: CardId::from(CARD_WINGS_OF_WIND),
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
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
        level: mk_data::units::get_unit(UNIT_MAGIC_FAMILIARS).unwrap().level,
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
        vec![CardId::from(CARD_WINGS_OF_WIND), CardId::from(CARD_WINGS_OF_WIND)];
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

    let mut state = create_solo_game(42, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    mk_engine::combat::execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
        ],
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
    state.players[0].hand = vec![CardId::from(CARD_WINGS_OF_WIND)];
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::DiscardThenContinue {
            eligible_indices: vec![0],
            destination: mk_types::enums::HandCardDestination::Discard,
        },
    }));
    let name = mk_data::cards::get_card(CARD_WINGS_OF_WIND).unwrap().name;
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

#[test]
fn circlet_of_proficiency_exposes_filtered_ordered_skill_ids_and_redacts_opponent() {
    const KIND_CIRCLET: &str = "circlet_of_proficiency";

    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    // Passive, BlockOnly, and influence-only (outside interaction) skills must be filtered out
    // of basic Circlet; common-pool order precedes player-owned skills and duplicates are removed.
    state.offers.common_skills = vec![
        SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY),
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        SkillId::from(SKILL_TOVAK_SHIELD_MASTERY),
        SkillId::from(SKILL_ARYTHEA_DARK_NEGOTIATION),
    ];
    state.players[0].skills = vec![
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        SkillId::from(SKILL_GOLDYX_RED_CRYSTAL_CRAFT),
    ];

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_basic = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
    };
    assert!(legal.actions.contains(&play_basic));
    apply_legal_action(&mut state, &mut undo, 0, &play_basic, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let expected_skills = vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS), SkillId::from(SKILL_GOLDYX_RED_CRYSTAL_CRAFT)];
    assert!(legal.actions.contains(&LegalAction::ResolveCircletOfProficiency {
        selection_index: 0,
    }));
    assert!(legal.actions.contains(&LegalAction::ResolveCircletOfProficiency {
        selection_index: 1,
    }));
    assert!(!legal.actions.contains(&LegalAction::ResolveCircletOfProficiency {
        selection_index: 2,
    }));

    let owner = to_client_state(&state, &state.players[0].id);
    let owner_pending = owner.players[0].pending.as_ref().unwrap();
    assert_eq!(owner_pending.kind, KIND_CIRCLET);
    assert_eq!(
        owner_pending.label,
        "Circlet of Proficiency: Choose a skill to use"
    );
    assert_eq!(owner_pending.skill_ids, expected_skills);
    assert_eq!(
        owner_pending.options,
        ["Use Arythea Dark Paths", "Use Goldyx Red Crystal Craft"]
    );
    assert!(owner_pending.card_ids.is_empty());
    assert!(owner_pending.phase.is_none());

    let opponent = to_client_state(&state, &state.players[1].id);
    let opp_pending = opponent.players[0].pending.as_ref().unwrap();
    assert_eq!(opp_pending.kind, KIND_CIRCLET);
    assert_eq!(opp_pending.label, "Circlet of Proficiency");
    assert!(opp_pending.options.is_empty());
    assert!(opp_pending.skill_ids.is_empty());
    assert!(opp_pending.card_ids.is_empty());
    assert!(opp_pending.phase.is_none());

    // Selecting index 1 must execute Red Crystal Craft (+Blue crystal, +Red mana),
    // not Dark Paths (+Move).
    let blue_before = state.players[0].crystals.blue;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 1 },
        legal.epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].crystals.blue, blue_before + 1);
    assert!(state.players[0]
        .pure_mana
        .iter()
        .any(|t| t.color == ManaColor::Red));
    assert_eq!(state.players[0].move_points, 0);

    // Powered Circlet: includes Passive and Interactive skills from offers.common_skills,
    // excludes already-owned skills in player.skills, exposes "Gain ..." labels, and redacts opponent view.
    let mut powered_state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    powered_state.round_phase = RoundPhase::PlayerTurns;
    powered_state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    powered_state.players[0].skills = vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS)];
    powered_state.offers.common_skills = vec![
        SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY),
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
        SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        SkillId::from(SKILL_TOVAK_SHIELD_MASTERY),
    ];
    let mut powered_undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&powered_state, 0, &powered_undo);
    let play_powered = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        mana_color: None,
    };
    assert!(legal.actions.contains(&play_powered));
    apply_legal_action(
        &mut powered_state,
        &mut powered_undo,
        0,
        &play_powered,
        legal.epoch,
    )
    .unwrap();

    let owner = to_client_state(&powered_state, &powered_state.players[0].id);
    let owner_pending = owner.players[0].pending.as_ref().unwrap();
    assert_eq!(
        owner_pending.label,
        "Circlet of Proficiency: Choose a skill to gain"
    );
    assert_eq!(
        owner_pending.skill_ids,
        vec![
            SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY),
            SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
            SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
            SkillId::from(SKILL_TOVAK_SHIELD_MASTERY),
        ]
    );
    assert_eq!(
        owner_pending.options,
        [
            "Gain Norowas Bonds Of Loyalty",
            "Gain Krang Mana Enhancement",
            "Gain Wolfhawk Wolfs Howl",
            "Gain Tovak Shield Mastery",
        ]
    );

    let opponent = to_client_state(&powered_state, &powered_state.players[1].id);
    let opp_pending = opponent.players[0].pending.as_ref().unwrap();
    assert_eq!(opp_pending.label, "Circlet of Proficiency");
    assert!(opp_pending.options.is_empty());
    assert!(opp_pending.skill_ids.is_empty());

    let legal = enumerate_legal_actions_with_undo(&powered_state, 0, &powered_undo);
    apply_legal_action(
        &mut powered_state,
        &mut powered_undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 3 },
        legal.epoch,
    )
    .unwrap();
    assert!(powered_state.players[0]
        .skills
        .contains(&SkillId::from(SKILL_TOVAK_SHIELD_MASTERY)));
    assert!(!powered_state
        .offers
        .common_skills
        .contains(&SkillId::from(SKILL_TOVAK_SHIELD_MASTERY)));
}

#[test]
fn tome_of_all_spells_exposes_phase_and_filtered_ordered_options_and_redacts_opponent() {
    use mk_engine::client_state::{PENDING_PHASE_SELECT_CARD, PENDING_PHASE_SELECT_SPELL};

    const KIND_TOME: &str = "tome_of_all_spells";

    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    // Mark player as interacting so selecting Charm triggers its interaction bonus choice.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].hand = vec![
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WINGS_OF_WIND),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
    ];
    state.offers.spells = vec![
        CardId::from(CARD_RESTORATION),
        CardId::from(CARD_WINGS_OF_WIND),
        CardId::from(CARD_CHARM),
    ];

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_basic = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
    };
    assert!(legal.actions.contains(&play_basic));
    apply_legal_action(&mut state, &mut undo, 0, &play_basic, legal.epoch).unwrap();

    // Phase 1 (SelectCard): wound (0) and spell Wings of Wind (1) are filtered out;
    // March (2) and Swiftness (3) retain their sparse hand indices.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 0 }));
    assert!(!legal
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 1 }));
    assert!(legal
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 2 }));
    assert!(legal
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 3 }));

    let owner = to_client_state(&state, &state.players[0].id);
    let owner_pending = owner.players[0].pending.as_ref().unwrap();
    assert_eq!(owner_pending.kind, KIND_TOME);
    assert_eq!(
        owner_pending.label,
        "Tome of All Spells: Choose a card to discard"
    );
    assert_eq!(owner_pending.phase.as_deref(), Some(PENDING_PHASE_SELECT_CARD));
    assert_eq!(
        owner_pending.card_ids,
        vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WINGS_OF_WIND),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
        ]
    );
    assert_eq!(
        owner_pending.options,
        [
            "Discard Wound",
            "Discard Wings of Wind",
            "Discard March",
            "Discard Swiftness",
        ]
    );
    assert!(owner_pending.skill_ids.is_empty());

    let opponent = to_client_state(&state, &state.players[1].id);
    let opp_pending = opponent.players[0].pending.as_ref().unwrap();
    assert_eq!(opp_pending.kind, KIND_TOME);
    assert_eq!(opp_pending.label, "Tome of All Spells");
    assert!(opp_pending.phase.is_none());
    assert!(opp_pending.options.is_empty());
    assert!(opp_pending.card_ids.is_empty());
    assert!(opp_pending.skill_ids.is_empty());

    // Discard Swiftness (White, index 3) -> transitions to SelectSpell with White spells only.
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 3 },
        legal.epoch,
    )
    .unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 0 }));
    assert!(legal
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 1 }));
    assert!(!legal
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 2 }));

    let owner = to_client_state(&state, &state.players[0].id);
    let owner_pending = owner.players[0].pending.as_ref().unwrap();
    assert_eq!(owner_pending.kind, KIND_TOME);
    assert_eq!(
        owner_pending.label,
        "Tome of All Spells: Choose a Spell (basic)"
    );
    assert_eq!(
        owner_pending.phase.as_deref(),
        Some(PENDING_PHASE_SELECT_SPELL)
    );
    assert_eq!(
        owner_pending.card_ids,
        vec![CardId::from(CARD_WINGS_OF_WIND), CardId::from(CARD_CHARM)]
    );
    assert_eq!(owner_pending.options, ["Cast Wings of Wind", "Cast Charm"]);
    assert!(owner_pending.skill_ids.is_empty());

    let opponent = to_client_state(&state, &state.players[1].id);
    let opp_pending = opponent.players[0].pending.as_ref().unwrap();
    assert_eq!(opp_pending.kind, KIND_TOME);
    assert_eq!(opp_pending.label, "Tome of All Spells");
    assert!(opp_pending.phase.is_none());
    assert!(opp_pending.options.is_empty());
    assert!(opp_pending.card_ids.is_empty());
    assert!(opp_pending.skill_ids.is_empty());

    // Selecting index 1 must cast Charm (+4 Influence and Charm's site bonus choice),
    // not Wings of Wind (0 Influence and flight distance choice).
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 1 },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(choice)) if choice.card_id == Some(CardId::from(CARD_CHARM))
    ));

    // Powered Tome SelectSpell label distinguishes powered mode while staying redacted to opponents.
    let mut powered = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    powered.round_phase = RoundPhase::PlayerTurns;
    powered.players[0].hand = vec![CardId::from(CARD_TOME_OF_ALL_SPELLS), CardId::from(CARD_SWIFTNESS)];
    powered.offers.spells = vec![CardId::from(CARD_MIND_READ)];
    let mut powered_undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&powered, 0, &powered_undo);
    apply_legal_action(
        &mut powered,
        &mut powered_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mana_color: None,
        },
        legal.epoch,
    )
    .unwrap();
    let legal = enumerate_legal_actions_with_undo(&powered, 0, &powered_undo);
    apply_legal_action(
        &mut powered,
        &mut powered_undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        legal.epoch,
    )
    .unwrap();
    let owner = to_client_state(&powered, &powered.players[0].id);
    let owner_pending = owner.players[0].pending.as_ref().unwrap();
    assert_eq!(
        owner_pending.label,
        "Tome of All Spells: Choose a Spell (powered)"
    );
    assert_eq!(
        owner_pending.phase.as_deref(),
        Some(PENDING_PHASE_SELECT_SPELL)
    );
    assert_eq!(owner_pending.card_ids, vec![CardId::from(CARD_MIND_READ)]);
    assert_eq!(owner_pending.options, ["Cast Mind Read"]);
    let opponent = to_client_state(&powered, &powered.players[1].id);
    let opp_pending = opponent.players[0].pending.as_ref().unwrap();
    assert_eq!(opp_pending.label, "Tome of All Spells");
    assert!(opp_pending.phase.is_none());
    assert!(opp_pending.options.is_empty());
    assert!(opp_pending.card_ids.is_empty());
}

#[test]
fn terrain_cost_reduction_client_phase_is_owner_only_and_effects_describe_cleanly() {
    use mk_data::cards::get_card;
    use mk_engine::client_state::{
        PENDING_PHASE_HEX_COST_REDUCTION, PENDING_PHASE_TERRAIN_COST_REDUCTION,
    };
    use mk_types::enums::{BasicManaColor, ManaColor, TileId};
    use mk_types::hex::HexCoord;
    use mk_types::state::{HexState, ManaToken, ManaTokenSource};

    const KIND_TCR: &str = "terrain_cost_reduction";

    // CardEffect::describe() + Choice description agreement for both new variants.
    let hex_effect = CardEffect::SelectHexForCostReduction {
        reduction: -1,
        minimum_cost: 2,
    };
    let terrain_effect = CardEffect::SelectTerrainForCostReduction {
        reduction: -2,
        minimum_cost: 1,
    };
    assert_eq!(
        hex_effect.describe().as_deref(),
        Some("Reduce 1 hex move cost by 1 (min 2)")
    );
    assert_eq!(
        terrain_effect.describe().as_deref(),
        Some("Reduce 1 terrain move cost by 2 (min 1)")
    );
    let druidic = get_card(CARD_BRAEVALAR_DRUIDIC_PATHS).unwrap();
    assert_eq!(
        druidic.basic_effect.describe().as_deref(),
        Some("Move 2, Reduce 1 hex move cost by 1 (min 2)")
    );
    assert_eq!(
        druidic.powered_effect.describe().as_deref(),
        Some("Move 4, Reduce 1 terrain move cost by 1 (min 2)")
    );

    let mut choice_state = create_two_player_game(42, Hero::Braevalar, Hero::Tovak);
    choice_state.round_phase = RoundPhase::PlayerTurns;
    choice_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![hex_effect.clone(), terrain_effect.clone()],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let opp = to_client_state(&choice_state, &choice_state.players[1].id);
    assert!(opp.players[0].pending.as_ref().unwrap().options.is_empty());
    assert_choice_agrees(&choice_state, 0, "Reduce 1 hex move cost by 1 (min 2)");
    assert_choice_agrees(&choice_state, 1, "Reduce 1 terrain move cost by 2 (min 1)");

    // ClientPendingInfo.phase owner-only visibility for Hex and Terrain modes.
    let origin = HexCoord::new(0, 0);
    let swamp = HexCoord::new(1, 0);
    let mut state = create_two_player_game(42, Hero::Braevalar, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)];
    state.players[0].position = Some(origin);
    state.map.hexes.clear();
    for (coord, terrain) in [(origin, mk_types::enums::Terrain::Plains), (swamp, mk_types::enums::Terrain::Swamp)] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    let mut hex_state = state.clone();
    let mut undo = UndoStack::new();
    let epoch = hex_state.action_epoch;
    apply_legal_action(
        &mut hex_state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        },
        epoch,
    )
    .unwrap();

    let owner = to_client_state(&hex_state, &hex_state.players[0].id);
    let owner_pending = owner.players[0].pending.as_ref().unwrap();
    assert_eq!(owner_pending.kind, KIND_TCR);
    assert_eq!(
        owner_pending.phase.as_deref(),
        Some(PENDING_PHASE_HEX_COST_REDUCTION)
    );
    let opponent = to_client_state(&hex_state, &hex_state.players[1].id);
    let opp_pending = opponent.players[0].pending.as_ref().unwrap();
    assert_eq!(opp_pending.kind, KIND_TCR);
    assert!(opp_pending.phase.is_none());

    let mut terrain_state = state;
    terrain_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut t_undo = UndoStack::new();
    let epoch = terrain_state.action_epoch;
    apply_legal_action(
        &mut terrain_state,
        &mut t_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    let owner = to_client_state(&terrain_state, &terrain_state.players[0].id);
    let owner_pending = owner.players[0].pending.as_ref().unwrap();
    assert_eq!(owner_pending.kind, KIND_TCR);
    assert_eq!(
        owner_pending.phase.as_deref(),
        Some(PENDING_PHASE_TERRAIN_COST_REDUCTION)
    );
    let opponent = to_client_state(&terrain_state, &terrain_state.players[1].id);
    let opp_pending = opponent.players[0].pending.as_ref().unwrap();
    assert_eq!(opp_pending.kind, KIND_TCR);
    assert!(opp_pending.phase.is_none());
}

#[test]
fn flight_destination_choice_describes_hex_and_cost_publicly() {
    use mk_types::{
        enums::{Terrain, TileId},
        hex::HexCoord,
        state::HexState,
    };

    let mut state = create_two_player_game(42, Hero::Goldyx, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].skills.push(SkillId::from(SKILL_GOLDYX_FLIGHT));
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    let adj = HexCoord::new(1, 0);
    let dist2 = HexCoord::new(2, 0);
    for coord in [origin, adj, dist2] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }
    state.players[0].position = Some(origin);
    state.players[0].move_points = 2;

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_FLIGHT),
        },
        legal.epoch,
    )
    .unwrap();

    assert_choice_agrees(&state, 0, "Fly to (1,0) (free)");
    assert_choice_agrees(&state, 1, "Fly to (2,0) (Move 2)");
}

#[test]
fn polarization_restricted_and_unrestricted_labels_agree_and_are_distinct() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: true,
        },
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
        legal.epoch,
    )
    .unwrap();

    assert_choice_agrees(&state, 0, "Token Red → Blue (cannot power Spells)");
    assert_choice_agrees(&state, 1, "Token Red → Blue");
}

#[test]
fn wolfs_howl_armor_and_attack_target_choices_agree_with_events() {
    use mk_types::ids::EnemyTokenId;

    let mut state = create_two_player_game(42, Hero::Wolfhawk, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].skills.push(SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL));
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        },
        legal.epoch,
    )
    .unwrap();

    state.current_player_index = 1;
    state.turn_order = vec![state.players[1].id.clone(), state.players[0].id.clone()];
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
    ];
    mk_engine::combat::execute_enter_combat(
        &mut state,
        1,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    // Swap player indices for assert_choice_agrees (which inspects player 0).
    let mut p0_combat_state = state.clone();
    p0_combat_state.players.swap(0, 1);
    p0_combat_state.current_player_index = 0;
    p0_combat_state.turn_order = vec![
        p0_combat_state.players[0].id.clone(),
        p0_combat_state.players[1].id.clone(),
    ];
    let legal_ret = enumerate_legal_actions_with_undo(&p0_combat_state, 0, &UndoStack::new());
    let mut ret_undo = UndoStack::new();
    apply_legal_action(
        &mut p0_combat_state,
        &mut ret_undo,
        0,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        },
        legal_ret.epoch,
    )
    .unwrap();

    let after_armor = assert_choice_agrees(&p0_combat_state, 0, "Armor -1: Prowlers");
    assert_choice_agrees(&after_armor, 1, "Attack -1: Diggers");
}

#[test]
fn energy_flow_spend_rival_unit_labels_agree_with_events() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("p1_healthy"),
        unit_id: UnitId::from(UNIT_UTEM_GUARDSMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("p1_wounded"),
        unit_id: UnitId::from(UNIT_UTEM_GUARDSMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let rival_id = state.players[1].id.clone();
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 3],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::EnergyFlowSpendRivalUnit {
            rival_player_id: rival_id,
            eligible_unit_indices: vec![0, 1],
            remaining_rival_ids: Vec::new(),
            max_level: 2,
        },
    }));

    assert_choice_agrees(&state, 0, "Skip");
    let spent_healthy =
        assert_choice_agrees(&state, 1, &format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak)"));
    assert_eq!(spent_healthy.players[1].units[0].state, UnitState::Spent);
    let spent_wounded = assert_choice_agrees(
        &state,
        2,
        &format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak) [wounded]"),
    );
    assert_eq!(spent_wounded.players[1].units[1].state, UnitState::Spent);
    assert!(spent_wounded.players[1].units[1].wounded);
}

#[test]
fn mana_meltdown_and_mana_radiance_choices_agree() {
    use mk_types::enums::BasicManaColor;

    let mut radiance_state = create_solo_game(42, Hero::Arythea);
    radiance_state.round_phase = RoundPhase::PlayerTurns;
    radiance_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(mk_data::cards::CARD_MANA_MELTDOWN)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 4],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::ManaMeltdownColorSelect {
            available_colors: mk_types::enums::ALL_BASIC_MANA_COLORS.to_vec(),
        },
    }));
    assert_choice_agrees(&radiance_state, 0, "Mana Radiance: Red");

    let mut gain_state = create_solo_game(42, Hero::Arythea);
    gain_state.round_phase = RoundPhase::PlayerTurns;
    gain_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(mk_data::cards::CARD_MANA_MELTDOWN)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 3],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::ManaMeltdownGainCrystal {
            lost_colors: vec![BasicManaColor::Red, BasicManaColor::Blue],
            optional: true,
        },
    }));
    assert_choice_agrees(&gain_state, 0, "Gain Red crystal");
    assert_choice_agrees(&gain_state, 2, "Skip");
}
