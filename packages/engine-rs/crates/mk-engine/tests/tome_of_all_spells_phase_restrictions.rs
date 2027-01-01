//! Phase and combat restriction tests for Tome of All Spells (#1852).

use mk_data::cards::{
    CARD_CHILL, CARD_CURE, CARD_DEMOLISH, CARD_EXPOSE, CARD_FIREBALL, CARD_FLAME_WALL, CARD_MARCH,
    CARD_POWER_OF_CRYSTALS, CARD_RAGE, CARD_SPACE_BENDING, CARD_SWIFTNESS,
    CARD_TOME_OF_ALL_SPELLS, CARD_TREMOR, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::scenarios::{get_scenario, SCENARIO_SOLO_CONQUEST};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_solo_game_with_scenario;
use mk_engine::undo::UndoStack;
use mk_types::enums::{BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, TimeOfDay};
use mk_types::ids::{CardId, CombatInstanceId, EnemyId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{
    ActivePending, EffectMode, PendingTomeOfAllSpells, TomeOfAllSpellsPhase,
};
use mk_types::state::{
    CombatEnemy, CombatState, GameState, ManaToken, ManaTokenSource,
};

const ENEMY_INST_0: &str = "enemy_0";

fn solo_conquest_462(hand: &[&str], offer_spells: &[&str]) -> GameState {
    let scenario = get_scenario(SCENARIO_SOLO_CONQUEST).expect("solo_conquest scenario exists");
    let mut state =
        create_solo_game_with_scenario(462, Hero::Arythea, scenario, SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state.offers.spells = offer_spells.iter().map(|id| CardId::from(*id)).collect();
    state
}

fn enter_combat(state: &mut GameState, phase: CombatPhase) {
    state.combat = Some(Box::new(CombatState {
        phase,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(ENEMY_INST_0),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: Default::default(),
        }],
        ..CombatState::default()
    }));
}

fn play_tome_action(powered: bool, hand_index: usize) -> LegalAction {
    if powered {
        LegalAction::PlayCardPowered {
            hand_index,
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mana_color: None,
        }
    } else {
        LegalAction::PlayCardBasic {
            hand_index,
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
        }
    }
}

fn give_mana_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

#[test]
fn tome_basic_blocks_cure_and_green_discard_in_all_combat_phases() {
    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::AssignDamage,
        CombatPhase::Attack,
    ] {
        // When Cure is the only Green offer spell and the player only holds a Green action card,
        // basic Tome must not be offered at all.
        let mut green_only = solo_conquest_462(
            &[CARD_TOME_OF_ALL_SPELLS, CARD_MARCH, CARD_WOUND],
            &[CARD_CURE],
        );
        enter_combat(&mut green_only, phase);
        let undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&green_only, 0, &undo);
        assert!(
            !legal.actions.contains(&play_tome_action(false, 0)),
            "basic Tome must not be playable in {phase:?} when Cure is the only Green offer spell"
        );
    }

    // In Attack phase with both Red Fireball and Green Cure in offer, playing basic Tome
    // must allow discarding Red Rage (index 1 after removing Tome) but reject Green March (index 0).
    let mut state = solo_conquest_462(
        &[CARD_TOME_OF_ALL_SPELLS, CARD_MARCH, CARD_RAGE, CARD_WOUND],
        &[CARD_CURE, CARD_FIREBALL],
    );
    enter_combat(&mut state, CombatPhase::Attack);
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_basic = play_tome_action(false, 0);
    assert!(legal.actions.contains(&play_basic));
    apply_legal_action(&mut state, &mut undo, 0, &play_basic, legal.epoch).unwrap();

    let select_card = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !select_card
            .actions
            .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 0 }),
        "Green March must not be discardable in Attack when Cure is the only Green offer spell"
    );
    assert!(
        select_card
            .actions
            .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 1 }),
        "Red Rage must remain discardable in Attack when Fireball is in offer"
    );
    let hand_before = state.players[0].hand.clone();
    let discard_before = state.players[0].discard.clone();
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            select_card.epoch,
        )
        .is_err(),
        "Rejecting Green March discard must error"
    );
    assert_eq!(state.players[0].hand, hand_before);
    assert_eq!(state.players[0].discard, discard_before);
}

#[test]
fn tome_basic_allows_cure_outside_combat_without_mana() {
    let mut state = solo_conquest_462(
        &[CARD_TOME_OF_ALL_SPELLS, CARD_MARCH, CARD_WOUND, CARD_WOUND],
        &[CARD_CURE],
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_basic = play_tome_action(false, 0);
    assert!(legal.actions.contains(&play_basic));
    apply_legal_action(&mut state, &mut undo, 0, &play_basic, legal.epoch).unwrap();

    let select_card = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(select_card
        .actions
        .contains(&LegalAction::ResolveTomeOfAllSpells { selection_index: 0 }));
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        select_card.epoch,
    )
    .unwrap();

    let select_spell = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        select_spell.actions,
        vec![
            LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            LegalAction::Undo,
        ]
    );
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        select_spell.epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 2);
    assert!(
        !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "Cure must heal both wounds from hand"
    );
    assert_eq!(
        state.players[0].hand.len(),
        2,
        "Cure must draw 1 replacement card per wound healed from hand"
    );
    assert_eq!(state.offers.spells, vec![CardId::from(CARD_CURE)]);
}

#[test]
fn tome_powered_disintegrate_allowed_only_in_attack_phase_and_matches_direct_play() {
    // Disintegrate (Demolish powered) must be blocked outside combat and in RangedSiege,
    // Block, and AssignDamage — both via powered Tome and via direct PlayCardPowered.
    for phase in [
        None,
        Some(CombatPhase::RangedSiege),
        Some(CombatPhase::Block),
        Some(CombatPhase::AssignDamage),
    ] {
        let mut tome_state =
            solo_conquest_462(&[CARD_TOME_OF_ALL_SPELLS, CARD_RAGE], &[CARD_DEMOLISH]);
        if let Some(p) = phase {
            enter_combat(&mut tome_state, p);
        }
        let undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&tome_state, 0, &undo);
        assert!(
            !legal.actions.contains(&play_tome_action(true, 0)),
            "powered Tome must not be playable in {phase:?} when Disintegrate is the only Red offer spell"
        );

        let mut direct_state = solo_conquest_462(&[CARD_DEMOLISH], &[]);
        direct_state.time_of_day = TimeOfDay::Night;
        give_mana_token(&mut direct_state, ManaColor::Red);
        give_mana_token(&mut direct_state, ManaColor::Black);
        if let Some(p) = phase {
            enter_combat(&mut direct_state, p);
        }
        let direct_legal = enumerate_legal_actions_with_undo(&direct_state, 0, &undo);
        assert!(
            !direct_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DEMOLISH
            )),
            "direct Disintegrate must not be playable in {phase:?}"
        );
    }

    // With another allowed Red combat spell present in RangedSiege/Block, powered Tome IS playable,
    // but Demolish (Disintegrate) must be omitted from SelectSpell.
    for (phase, other_red) in [
        (CombatPhase::RangedSiege, CARD_FIREBALL),
        (CombatPhase::Block, CARD_FLAME_WALL),
    ] {
        let mut state = solo_conquest_462(
            &[CARD_TOME_OF_ALL_SPELLS, CARD_RAGE],
            &[CARD_DEMOLISH, other_red],
        );
        enter_combat(&mut state, phase);
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &play_tome_action(true, 0), legal.epoch)
            .unwrap();
        let select_card = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            select_card.epoch,
        )
        .unwrap();
        match &state.players[0].pending.active {
            Some(ActivePending::TomeOfAllSpells(tome)) => {
                assert_eq!(tome.available_spells, vec![CardId::from(other_red)]);
            }
            other => panic!("expected SelectSpell in {phase:?}, got {other:?}"),
        }
    }

    // Control: in Attack phase during Day with zero mana, powered Tome casts Disintegrate
    // and defeats the enemy; direct Disintegrate is also legal at Night with mana.
    let mut attack_tome =
        solo_conquest_462(&[CARD_TOME_OF_ALL_SPELLS, CARD_RAGE], &[CARD_DEMOLISH]);
    enter_combat(&mut attack_tome, CombatPhase::Attack);
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&attack_tome, 0, &undo);
    apply_legal_action(
        &mut attack_tome,
        &mut undo,
        0,
        &play_tome_action(true, 0),
        legal.epoch,
    )
    .unwrap();
    let select_card = enumerate_legal_actions_with_undo(&attack_tome, 0, &undo);
    apply_legal_action(
        &mut attack_tome,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        select_card.epoch,
    )
    .unwrap();
    let select_spell = enumerate_legal_actions_with_undo(&attack_tome, 0, &undo);
    apply_legal_action(
        &mut attack_tome,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        select_spell.epoch,
    )
    .unwrap();
    assert!(attack_tome.combat.as_ref().unwrap().enemies[0].is_defeated);

    let mut attack_direct = solo_conquest_462(&[CARD_DEMOLISH], &[]);
    attack_direct.time_of_day = TimeOfDay::Night;
    give_mana_token(&mut attack_direct, ManaColor::Red);
    give_mana_token(&mut attack_direct, ManaColor::Black);
    enter_combat(&mut attack_direct, CombatPhase::Attack);
    let direct_legal = enumerate_legal_actions_with_undo(&attack_direct, 0, &undo);
    assert!(direct_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DEMOLISH
    )));
}

#[test]
fn tome_valid_combat_spells_remain_allowed_without_mana() {
    let cases = [
        // (offer_spell, hand_action, powered, allowed_phases, blocked_phases)
        (
            CARD_CURE, // powered = Disease
            CARD_MARCH,
            true,
            vec![CombatPhase::Block, CombatPhase::Attack],
            vec![CombatPhase::RangedSiege, CombatPhase::AssignDamage],
        ),
        (
            CARD_FIREBALL,
            CARD_RAGE,
            false,
            vec![CombatPhase::RangedSiege, CombatPhase::Attack],
            vec![CombatPhase::Block, CombatPhase::AssignDamage],
        ),
        (
            CARD_CHILL,
            CARD_POWER_OF_CRYSTALS,
            false,
            vec![
                CombatPhase::RangedSiege,
                CombatPhase::Block,
                CombatPhase::Attack,
            ],
            vec![CombatPhase::AssignDamage],
        ),
        (
            CARD_EXPOSE,
            CARD_SWIFTNESS,
            false,
            vec![
                CombatPhase::RangedSiege,
                CombatPhase::Block,
                CombatPhase::Attack,
            ],
            vec![CombatPhase::AssignDamage],
        ),
    ];

    for (spell, action_card, powered, allowed_phases, blocked_phases) in cases {
        let mut outside = solo_conquest_462(&[CARD_TOME_OF_ALL_SPELLS, action_card], &[spell]);
        outside.time_of_day = TimeOfDay::Day;
        let undo = UndoStack::new();
        assert!(
            !enumerate_legal_actions_with_undo(&outside, 0, &undo)
                .actions
                .contains(&play_tome_action(powered, 0)),
            "{spell} (powered={powered}) must be blocked outside combat"
        );

        for phase in allowed_phases {
            let mut state = solo_conquest_462(&[CARD_TOME_OF_ALL_SPELLS, action_card], &[spell]);
            state.time_of_day = TimeOfDay::Day;
            enter_combat(&mut state, phase);
            let mut undo = UndoStack::new();
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                legal.actions.contains(&play_tome_action(powered, 0)),
                "{spell} (powered={powered}) must remain allowed in {phase:?} with zero mana"
            );
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &play_tome_action(powered, 0),
                legal.epoch,
            )
            .unwrap();
            let select_card = enumerate_legal_actions_with_undo(&state, 0, &undo);
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
                select_card.epoch,
            )
            .unwrap();
            match &state.players[0].pending.active {
                Some(ActivePending::TomeOfAllSpells(tome)) => {
                    assert_eq!(tome.phase, TomeOfAllSpellsPhase::SelectSpell);
                    assert_eq!(tome.available_spells, vec![CardId::from(spell)]);
                }
                other => panic!("expected SelectSpell for {spell} in {phase:?}, got {other:?}"),
            }
        }

        for phase in blocked_phases {
            let mut state = solo_conquest_462(&[CARD_TOME_OF_ALL_SPELLS, action_card], &[spell]);
            state.time_of_day = TimeOfDay::Day;
            enter_combat(&mut state, phase);
            let undo = UndoStack::new();
            assert!(
                !enumerate_legal_actions_with_undo(&state, 0, &undo)
                    .actions
                    .contains(&play_tome_action(powered, 0)),
                "{spell} (powered={powered}) must be blocked in {phase:?}"
            );
        }
    }
}

#[test]
fn tome_select_spell_revalidates_phase_and_preserves_sparse_indices() {
    let mut state = solo_conquest_462(&[], &[CARD_CURE, CARD_TREMOR]);
    enter_combat(&mut state, CombatPhase::Attack);
    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(
        PendingTomeOfAllSpells {
            source_card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mode: EffectMode::Basic,
            phase: TomeOfAllSpellsPhase::SelectSpell,
            discarded_color: Some(BasicManaColor::Green),
            available_spells: vec![CardId::from(CARD_CURE), CardId::from(CARD_TREMOR)],
        },
    ));
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal.actions,
        vec![LegalAction::ResolveTomeOfAllSpells { selection_index: 1 }]
    );

    let pending_before = serde_json::to_value(&state.players[0].pending.active).unwrap();
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        legal.epoch,
    )
    .is_err());
    assert_eq!(
        serde_json::to_value(&state.players[0].pending.active).unwrap(),
        pending_before
    );

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 1 },
        legal.epoch,
    )
    .unwrap();
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(choice)) if choice.card_id == Some(CardId::from(CARD_TREMOR))
    ));
}

#[test]
fn tome_dual_color_action_card_filters_disallowed_color_spell_in_combat() {
    let mut state = solo_conquest_462(
        &[CARD_TOME_OF_ALL_SPELLS, CARD_POWER_OF_CRYSTALS],
        &[CARD_CURE, CARD_CHILL],
    );
    enter_combat(&mut state, CombatPhase::Attack);
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &play_tome_action(false, 0),
        legal.epoch,
    )
    .unwrap();
    let select_card = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        select_card.actions,
        vec![
            LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            LegalAction::Undo,
        ]
    );
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        select_card.epoch,
    )
    .unwrap();
    match &state.players[0].pending.active {
        Some(ActivePending::TomeOfAllSpells(tome)) => {
            assert_eq!(tome.available_spells, vec![CardId::from(CARD_CHILL)]);
        }
        other => panic!("expected SelectSpell with Chill only, got {other:?}"),
    }
}

#[test]
fn tome_unmatched_color_outside_combat_is_unresolvable_and_rejected() {
    let mut state = solo_conquest_462(&[CARD_TOME_OF_ALL_SPELLS, CARD_RAGE], &[CARD_CURE]);
    let undo = UndoStack::new();
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&play_tome_action(false, 0)));

    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(
        PendingTomeOfAllSpells {
            source_card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mode: EffectMode::Basic,
            phase: TomeOfAllSpellsPhase::SelectCard,
            discarded_color: None,
            available_spells: Vec::new(),
        },
    ));
    let mut undo = UndoStack::new();
    let hand_before = state.players[0].hand.clone();
    let discard_before = state.players[0].discard.clone();
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        epoch,
    )
    .is_err());
    assert_eq!(state.players[0].hand, hand_before);
    assert_eq!(state.players[0].discard, discard_before);
}

#[test]
fn tome_space_and_time_bending_respect_phase_rules() {
    // Space Bending basic uses RuleOverride ApplyModifiers (NeutralCombatUseful in cards.rs),
    // so Tome matches direct play: allowed outside combat and in Attack, blocked in AssignDamage.
    let mut basic = solo_conquest_462(
        &[CARD_TOME_OF_ALL_SPELLS, CARD_POWER_OF_CRYSTALS],
        &[CARD_SPACE_BENDING],
    );
    let undo = UndoStack::new();
    assert!(enumerate_legal_actions_with_undo(&basic, 0, &undo)
        .actions
        .contains(&play_tome_action(false, 0)));
    enter_combat(&mut basic, CombatPhase::Attack);
    let mut direct_basic = solo_conquest_462(&[CARD_SPACE_BENDING], &[]);
    give_mana_token(&mut direct_basic, ManaColor::Blue);
    enter_combat(&mut direct_basic, CombatPhase::Attack);
    let direct_allowed = enumerate_legal_actions_with_undo(&direct_basic, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING));
    assert_eq!(
        enumerate_legal_actions_with_undo(&basic, 0, &undo)
            .actions
            .contains(&play_tome_action(false, 0)),
        direct_allowed,
        "Tome basic Space Bending must match direct play eligibility in Attack"
    );
    enter_combat(&mut basic, CombatPhase::AssignDamage);
    assert!(!enumerate_legal_actions_with_undo(&basic, 0, &undo)
        .actions
        .contains(&play_tome_action(false, 0)));

    // Time Bending (Space Bending powered, Special): allowed outside combat and Attack,
    // blocked in AssignDamage.
    let mut time_bending = solo_conquest_462(
        &[CARD_TOME_OF_ALL_SPELLS, CARD_POWER_OF_CRYSTALS],
        &[CARD_SPACE_BENDING],
    );
    assert!(enumerate_legal_actions_with_undo(&time_bending, 0, &undo)
        .actions
        .contains(&play_tome_action(true, 0)));
    enter_combat(&mut time_bending, CombatPhase::Attack);
    assert!(enumerate_legal_actions_with_undo(&time_bending, 0, &undo)
        .actions
        .contains(&play_tome_action(true, 0)));
    enter_combat(&mut time_bending, CombatPhase::AssignDamage);
    assert!(!enumerate_legal_actions_with_undo(&time_bending, 0, &undo)
        .actions
        .contains(&play_tome_action(true, 0)));
}
