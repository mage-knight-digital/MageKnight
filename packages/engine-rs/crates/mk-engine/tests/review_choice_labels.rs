use mk_engine::{client_state::to_client_state, setup::create_solo_game};
use mk_types::{
    enums::Hero,
    ids::UnitInstanceId,
    pending::{ActivePending, AltemMagesManaScaling, UnitAbilityChoiceOption},
};

const TEST_UNIT: &str = "test_unit";

#[test]
fn call_to_arms_ability_labels_are_readable_and_distinct() {
    use mk_types::{
        effect::CardEffect,
        enums::{CombatType, Element},
        pending::{ChoiceResolution, PendingChoice},
    };
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 2],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::CallToArmsAbilitySelect {
            ability_entries: vec![
                (
                    0,
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                ),
                (
                    1,
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Ranged,
                        element: Element::Physical,
                    },
                ),
            ],
        },
    }));
    let view = to_client_state(&state, &state.players[0].id);
    assert_eq!(
        view.players[0].pending.as_ref().unwrap().options,
        ["Attack 3", "Ranged Attack 2"]
    );
}

#[test]
fn altem_mages_labels_distinguish_mana_costs_for_equal_attacks() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
        unit_instance_id: UnitInstanceId::from(TEST_UNIT),
        options: vec![
            UnitAbilityChoiceOption::GainColdFireAttack {
                value: 6,
                mana_cost: AltemMagesManaScaling::Blue,
            },
            UnitAbilityChoiceOption::GainColdFireAttack {
                value: 6,
                mana_cost: AltemMagesManaScaling::Red,
            },
        ],
        wound_self: false,
        remaining_choices: 0,
    });
    let view = to_client_state(&state, &state.players[0].id);
    let labels = &view.players[0].pending.as_ref().unwrap().options;
    assert!(labels[0].contains("Blue"));
    assert!(labels[1].contains("Red"));
    assert_ne!(labels[0], labels[1]);
}

#[test]
fn mana_bolt_labels_distinguish_gold_token_attacks() {
    use mk_types::{
        effect::CardEffect,
        enums::{AttackElement, CombatType, ManaColor},
        pending::{ChoiceResolution, PendingChoice},
    };
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        continuation: vec![],
        movement_bonus_applied: false,
        options: vec![CardEffect::Noop; 2],
        resolution: ChoiceResolution::ManaBoltTokenSelect {
            token_options: vec![
                (ManaColor::Gold, CombatType::Melee, AttackElement::Ice, 8),
                (ManaColor::Gold, CombatType::Ranged, AttackElement::Ice, 6),
            ],
        },
    }));
    let view = to_client_state(&state, &state.players[0].id);
    let labels = &view.players[0].pending.as_ref().unwrap().options;
    assert!(labels[0].contains("8") && labels[0].contains("Melee"));
    assert!(labels[1].contains("6") && labels[1].contains("Ranged"));
    assert_ne!(labels[0], labels[1]);
}

#[test]
fn sacrifice_label_shows_crystals_spent_and_total_attack() {
    use mk_types::{
        effect::CardEffect,
        enums::{AttackElement, BasicManaColor, CombatType},
        pending::{ChoiceResolution, PendingChoice},
    };
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        continuation: vec![],
        movement_bonus_applied: false,
        options: vec![CardEffect::Noop],
        resolution: ChoiceResolution::SacrificePairSelect {
            pair_options: vec![(
                BasicManaColor::Green,
                BasicManaColor::Blue,
                CombatType::Melee,
                AttackElement::Ice,
                4,
                2,
            )],
        },
    }));
    let view = to_client_state(&state, &state.players[0].id);
    let label = &view.players[0].pending.as_ref().unwrap().options[0];
    assert!(
        label.contains("Green")
            && label.contains("Blue")
            && label.contains("2")
            && label.contains("8")
            && label.contains("Ice")
    );
}

#[test]
fn pure_magic_labels_show_payment_and_resulting_effect() {
    use mk_types::{
        effect::CardEffect,
        enums::ManaColor,
        pending::{ChoiceResolution, PendingChoice},
    };
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        continuation: vec![],
        movement_bonus_applied: false,
        options: vec![
            CardEffect::GainMove { amount: 3 },
            CardEffect::GainInfluence { amount: 3 },
        ],
        resolution: ChoiceResolution::PureMagicConsume {
            token_colors: vec![ManaColor::Gold; 2],
        },
    }));
    let view = to_client_state(&state, &state.players[0].id);
    let labels = &view.players[0].pending.as_ref().unwrap().options;
    assert!(labels[0].contains("Gold") && labels[0].contains("Move"));
    assert!(labels[1].contains("Gold") && labels[1].contains("Influence"));
}

#[test]
fn discard_label_includes_the_selected_effect() {
    use mk_types::{
        effect::CardEffect,
        ids::CardId,
        pending::{ChoiceResolution, PendingChoice},
    };
    const CARD: &str = "stamina";
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD)];
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        continuation: vec![],
        movement_bonus_applied: false,
        options: vec![CardEffect::GainHealing { amount: 3 }],
        resolution: ChoiceResolution::DiscardThenContinue {
            eligible_indices: vec![0],
        },
    }));
    let view = to_client_state(&state, &state.players[0].id);
    let label = &view.players[0].pending.as_ref().unwrap().options[0];
    assert!(label.contains("Stamina") && label.contains("Heal") && label.contains("3"));
}

#[test]
fn ready_units_choice_shows_remaining_budget() {
    use mk_types::{
        effect::CardEffect,
        enums::UnitState,
        ids::UnitId,
        pending::{ChoiceResolution, PendingChoice},
        state::PlayerUnit,
    };
    const UNIT: &str = "magic_familiars";
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_UNIT),
        unit_id: UnitId::from(UNIT),
        level: 1,
        state: UnitState::Spent,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        continuation: vec![],
        movement_bonus_applied: false,
        options: vec![CardEffect::Noop; 2],
        resolution: ChoiceResolution::ReadyUnitsBudgetSelect {
            eligible_unit_indices: vec![0],
            remaining_levels: 3,
        },
    }));
    let view = to_client_state(&state, &state.players[0].id);
    let labels = &view.players[0].pending.as_ref().unwrap().options;
    assert_eq!(labels[0], "Done");
    assert!(labels[1].contains("3") && labels[1].contains("budget"));
}
