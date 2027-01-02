use mk_data::cards::{
    CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_CONCENTRATION, CARD_CRYSTALLIZE, CARD_DETERMINATION,
    CARD_FIREBALL, CARD_GOLDYX_WILL_FOCUS, CARD_IMPROVISATION, CARD_IN_NEED, CARD_MAGIC_TALENT,
    CARD_MANA_DRAW, CARD_MARCH, CARD_NOROWAS_REJUVENATE, CARD_POWER_OF_CRYSTALS, CARD_PURE_MAGIC,
    CARD_RAGE, CARD_REGENERATION, CARD_STAMINA, CARD_SWIFTNESS, CARD_THREATEN, CARD_TRANQUILITY,
    CARD_WOUND,
};
use mk_data::enemies::ENEMY_DIGGERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    first_reconnaissance, full_conquest_2p, SCENARIO_FIRST_RECONNAISSANCE,
    SCENARIO_FULL_CONQUEST_2P,
};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::UNIT_PEASANTS;
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{
        create_multiplayer_game, create_solo_game, create_solo_game_with_scenario,
        place_initial_tiles,
    },
    undo::UndoStack,
};
use mk_types::{
    enums::{
        CombatPhase, Hero, ManaColor, PvpDefenderAttendance, RoundPhase, SidewaysAs, Terrain,
        TileId, TimeOfDay, UnitState,
    },
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, PlayerId, SourceDieId, UnitId, UnitInstanceId},
    legal_action::LegalAction as A,
    pending::{ActivePending, ChoiceResolution},
    scoring::ExpansionId,
    state::{GameState, HexState, ManaToken, ManaTokenSource, PlayerUnit, SourceDie},
};

const TEST_PEASANTS_INSTANCE_ID: &str = "u_peasants_0";
const TEST_SOURCE_DIE_GREEN_ID: &str = "die_green_0";
const TEST_PVP_PLAYER_0_ID: &str = "player_0";
const TEST_PVP_PLAYER_1_ID: &str = "player_1";

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn legal_actions(state: &GameState, undo: &UndoStack) -> Vec<A> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let all = legal_actions(state, undo);
    all.iter()
        .find(|a| pred(a))
        .cloned()
        .unwrap_or_else(|| panic!("expected matching legal action; available: {all:?}"))
}

fn has_basic_card(state: &GameState, undo: &UndoStack, target_card_id: &str) -> bool {
    legal_actions(state, undo).iter().any(|a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == target_card_id)
    })
}

fn has_powered_card(state: &GameState, undo: &UndoStack, target_card_id: &str) -> bool {
    legal_actions(state, undo).iter().any(|a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == target_card_id)
    })
}

fn boost_target_card_ids(state: &GameState) -> Vec<&str> {
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => match &pc.resolution {
            ChoiceResolution::BoostTarget {
                eligible_hand_indices,
            } => eligible_hand_indices
                .iter()
                .map(|&hi| state.players[0].hand[hi].as_str())
                .collect(),
            other => panic!("expected BoostTarget resolution, got {other:?}"),
        },
        other => panic!("expected BoostTarget pending Choice, got {other:?}"),
    }
}

fn push_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn make_spent_peasants() -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_PEASANTS_INSTANCE_ID),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Spent,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn setup_solo_turn(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    let mut state = create_solo_game_with_scenario(seed, hero, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    (state, undo)
}

fn advance_combat_to_phase(state: &mut GameState, undo: &mut UndoStack, target_phase: CombatPhase) {
    while state.combat.as_ref().unwrap().phase != target_phase {
        let phase = state.combat.as_ref().unwrap().phase;
        if phase == CombatPhase::AssignDamage {
            if let Some(assign) = legal_actions(state, undo)
                .into_iter()
                .find(|a| matches!(a, A::AssignDamageToHero { .. }))
            {
                checked(state, undo, &assign);
            } else {
                checked(state, undo, &A::EndCombatPhase);
            }
        } else {
            checked(state, undo, &A::EndCombatPhase);
        }
    }
}

fn setup_solo_combat(
    seed: u32,
    hero: Hero,
    enemies: &[&str],
    target_phase: CombatPhase,
) -> (GameState, UndoStack) {
    let (mut state, mut undo) = setup_solo_turn(seed, hero);
    let tokens: Vec<EnemyTokenId> = enemies
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
        .collect();
    execute_enter_combat(
        &mut state,
        0,
        &tokens,
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter combat");
    advance_combat_to_phase(&mut state, &mut undo, target_phase);
    (state, undo)
}

fn setup_solo_combat_attack_after_clean_block(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let (mut state, mut undo) =
        setup_solo_combat(seed, hero, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![CardId::from(CARD_DETERMINATION)];
    let play_det = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
    });
    checked(&mut state, &mut undo, &play_det);
    let declare_block = find_checked(&state, &undo, |a| matches!(a, A::DeclareBlock { .. }));
    checked(&mut state, &mut undo, &declare_block);
    advance_combat_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    (state, undo)
}

// =============================================================================
// 1. Combat-forbidden healing cards (`Tranquility`, `Regeneration`, `Rejuvenate`)
// =============================================================================

#[test]
fn concentration_powered_forbidden_in_combat_with_tranquility_alone_from_setup() {
    // Pure zero-injection `from_setup` trace (Seed 4, Arythea, First Reconnaissance Turn 1).
    let mut state = create_solo_game(4, Hero::Arythea);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    let setup_trace = [
        A::PlayCardSideways {
            hand_index: 1,
            card_id: CardId::from(CARD_RAGE),
            sideways_as: SidewaysAs::Move,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(CARD_MANA_DRAW),
            sideways_as: SidewaysAs::Move,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(CARD_IMPROVISATION),
            sideways_as: SidewaysAs::Move,
        },
        A::Move {
            target: HexCoord::new(1, -1),
            cost: 3,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(CARD_THREATEN),
            sideways_as: SidewaysAs::Move,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(CARD_CRYSTALLIZE),
            sideways_as: SidewaysAs::Move,
        },
        A::Move {
            target: HexCoord::new(2, -2),
            cost: 2,
        },
        A::ChallengeRampaging {
            hex: HexCoord::new(3, -3),
        },
        A::EndCombatPhase,
    ];
    for act in &setup_trace {
        checked(&mut state, &mut undo, act);
    }

    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(
        state.players[0].hand,
        vec![
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_CONCENTRATION),
        ]
    );

    let actions = legal_actions(&state, &undo);
    assert!(
        !actions.iter().any(|a| matches!(
            a,
            A::PlayCardBasic { card_id, .. } | A::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_TRANQUILITY
        )),
        "direct Tranquility must remain forbidden in combat"
    );
    assert!(
        !has_powered_card(&state, &undo, CARD_CONCENTRATION),
        "Concentration powered must NOT be offered in combat when only Tranquility is in hand; actions={actions:?}"
    );
    assert!(
        actions.iter().any(|a| matches!(
            a,
            A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
        )),
        "Concentration basic must remain legal in combat"
    );
}

#[test]
fn combat_forbidden_healing_cards_excluded_from_card_boost_enumeration_and_execution() {
    for (booster, hero, expected_block) in [
        (CARD_CONCENTRATION, Hero::Arythea, 7),
        (CARD_GOLDYX_WILL_FOCUS, Hero::Goldyx, 8),
    ] {
        for forbidden_card in [
            CARD_TRANQUILITY,
            CARD_REGENERATION,
            CARD_NOROWAS_REJUVENATE,
        ] {
            // 0 eligible targets: booster + healing-icon card alone -> powered booster NOT offered.
            let (mut state, undo) =
                setup_solo_combat(310, hero, &[ENEMY_DIGGERS], CombatPhase::Block);
            state.source.dice.clear();
            state.players[0].pure_mana.clear();
            push_token(&mut state, ManaColor::Green);
            state.players[0].units.push(make_spent_peasants());
            state.players[0].hand = vec![
                CardId::from(booster),
                CardId::from(forbidden_card),
                CardId::from(CARD_WOUND),
            ];
            assert!(
                has_basic_card(&state, &undo, booster),
                "{booster} basic must remain legal in combat"
            );
            assert!(
                !has_powered_card(&state, &undo, booster),
                "{booster} powered must NOT be offered in combat with only {forbidden_card}"
            );

            // 1 eligible target + 1 combat-forbidden card: excludes healing card and auto-selects Determination.
            let (mut state, mut undo) =
                setup_solo_combat(311, hero, &[ENEMY_DIGGERS], CombatPhase::Block);
            state.source.dice.clear();
            state.players[0].pure_mana.clear();
            push_token(&mut state, ManaColor::Green);
            state.players[0].units.push(make_spent_peasants());
            state.players[0].hand = vec![
                CardId::from(booster),
                CardId::from(forbidden_card),
                CardId::from(CARD_DETERMINATION),
                CardId::from(CARD_WOUND),
            ];

            let play_booster = find_checked(&state, &undo, |a| {
                matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == booster)
            });
            checked(&mut state, &mut undo, &play_booster);

            assert!(
                state.players[0].pending.active.is_none(),
                "{booster} must exclude {forbidden_card} and auto-select Determination"
            );
            assert_eq!(state.players[0].combat_accumulator.block, expected_block);
            assert!(
                state.players[0]
                    .hand
                    .iter()
                    .any(|c| c.as_str() == forbidden_card),
                "{forbidden_card} must remain untouched in hand"
            );
        }
    }
}

#[test]
fn control_healing_cards_allowed_as_card_boost_targets_outside_combat() {
    // Tranquility + March outside combat: BoostTarget offers both; picking Tranquility opens its Choice.
    {
        let (mut state, mut undo) = setup_solo_turn(312, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(
            boost_target_card_ids(&state),
            vec![CARD_TRANQUILITY, CARD_MARCH]
        );

        let deck_before = state.players[0].deck.len();
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        // Tranquility choice: option 0 = Heal 2, option 1 = Draw 2.
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert_eq!(deck_before - state.players[0].deck.len(), 2);
    }

    // Regeneration + March outside combat (with wound in hand): BoostTarget offers both.
    {
        let (mut state, mut undo) = setup_solo_turn(313, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(
            boost_target_card_ids(&state),
            vec![CARD_REGENERATION, CARD_MARCH]
        );
    }
}

// =============================================================================
// 2. Combat-forbidden `Power of Crystals`
// =============================================================================

#[test]
fn boost_target_excludes_combat_forbidden_power_of_crystals_and_auto_selects_rage() {
    // 0 eligible targets in combat Attack: Power of Crystals alone -> Concentration powered NOT offered.
    {
        let (mut state, undo) = setup_solo_combat_attack_after_clean_block(320, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_POWER_OF_CRYSTALS),
        ];
        assert!(
            has_basic_card(&state, &undo, CARD_CONCENTRATION),
            "Concentration basic must remain legal in combat Attack"
        );
        assert!(
            !has_powered_card(&state, &undo, CARD_CONCENTRATION),
            "Concentration powered must NOT be offered in combat with only Power of Crystals"
        );
    }

    // 1 eligible target (Rage) + Power of Crystals: excludes Power of Crystals and auto-selects Rage.
    for (booster, hero, expected_attack) in [
        (CARD_CONCENTRATION, Hero::Arythea, 6),
        (CARD_GOLDYX_WILL_FOCUS, Hero::Goldyx, 7),
    ] {
        let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(321, hero);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(booster),
            CardId::from(CARD_POWER_OF_CRYSTALS),
            CardId::from(CARD_RAGE),
        ];

        let play_booster = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == booster)
        });
        checked(&mut state, &mut undo, &play_booster);

        assert!(
            state.players[0].pending.active.is_none(),
            "{booster} must exclude combat-forbidden Power of Crystals and auto-select Rage"
        );
        assert_eq!(
            state.players[0].combat_accumulator.attack.normal,
            expected_attack
        );
        assert_eq!(
            state.players[0].hand,
            vec![CardId::from(CARD_POWER_OF_CRYSTALS)]
        );
    }

    // 2 eligible targets (Rage, Swiftness) + Power of Crystals: BoostTarget offers ONLY [Rage, Swiftness].
    {
        let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(322, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_POWER_OF_CRYSTALS),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(boost_target_card_ids(&state), vec![CARD_RAGE, CARD_SWIFTNESS]);

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    }
}

#[test]
fn control_power_of_crystals_allowed_as_card_boost_target_outside_combat() {
    let (mut state, mut undo) = setup_solo_turn(323, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_POWER_OF_CRYSTALS),
        CardId::from(CARD_MARCH),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);
    assert_eq!(
        boost_target_card_ids(&state),
        vec![CARD_POWER_OF_CRYSTALS, CARD_MARCH]
    );

    // Choose Power of Crystals (0), then Move 4 + 2 = 6 (option 0).
    checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
    checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].move_points, 6);
}

// =============================================================================
// 3. Unpayable mandatory-cost cards (`Pure Magic`, `Magic Talent`, `Mana Draw`)
// =============================================================================

#[test]
fn boost_target_excludes_unpayable_pure_magic_with_zero_mana_and_auto_selects_march() {
    // 0 eligible targets: sole Green mana spent on booster leaves 0 mana for Pure Magic.
    {
        let (mut state, undo) = setup_solo_turn(330, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_PURE_MAGIC),
        ];
        assert!(
            has_basic_card(&state, &undo, CARD_CONCENTRATION),
            "Concentration basic must remain legal on normal turn"
        );
        assert!(
            !has_powered_card(&state, &undo, CARD_CONCENTRATION),
            "Concentration powered must NOT be offered when Pure Magic cannot be paid post-booster"
        );
    }

    // 1 eligible target (March) + unpayable Pure Magic (0 mana remaining).
    for (booster, hero, expected_move) in [
        (CARD_CONCENTRATION, Hero::Arythea, 6),
        (CARD_GOLDYX_WILL_FOCUS, Hero::Goldyx, 7),
    ] {
        let (mut state, mut undo) = setup_solo_turn(331, hero);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(booster),
            CardId::from(CARD_PURE_MAGIC),
            CardId::from(CARD_MARCH),
        ];

        let play_booster = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == booster)
        });
        checked(&mut state, &mut undo, &play_booster);

        assert!(
            state.players[0].pending.active.is_none(),
            "{booster} must exclude unpayable Pure Magic after booster mana is spent and auto-select March"
        );
        assert_eq!(state.players[0].move_points, expected_move);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_PURE_MAGIC)]);
    }

    // Remaining Red mana outside combat cannot pay Pure Magic (Red = Attack, combat-only).
    {
        let (mut state, mut undo) = setup_solo_turn(332, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Red);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_PURE_MAGIC),
            CardId::from(CARD_MARCH),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 6);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_PURE_MAGIC)]);
    }

    // 2 eligible targets (March, Stamina) + unpayable Pure Magic -> BoostTarget offers ONLY [March, Stamina].
    {
        let (mut state, mut undo) = setup_solo_turn(333, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_PURE_MAGIC),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(boost_target_card_ids(&state), vec![CARD_MARCH, CARD_STAMINA]);
    }
}

#[test]
fn control_pure_magic_allowed_as_card_boost_target_when_mana_remains() {
    // Outside combat with 2 Green tokens: Concentration spends 1 Green, Pure Magic spends the 2nd -> Move 9.
    {
        let (mut state, mut undo) = setup_solo_turn(334, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_PURE_MAGIC),
            CardId::from(CARD_MARCH),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(
            boost_target_card_ids(&state),
            vec![CARD_PURE_MAGIC, CARD_MARCH]
        );

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].move_points, 9);
    }

    // In Combat Attack with 1 Green + 1 Red token: Pure Magic spends Red -> Melee Attack 9.
    {
        let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(335, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Red);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_PURE_MAGIC),
            CardId::from(CARD_RAGE),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(
            boost_target_card_ids(&state),
            vec![CARD_PURE_MAGIC, CARD_RAGE]
        );

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 9);
    }
}

#[test]
fn control_boost_target_excludes_unpayable_magic_talent_and_exhausted_mana_draw() {
    // Magic Talent powered with 0 mana remaining after Concentration -> excluded, March auto-selects.
    {
        let (mut state, mut undo) = setup_solo_turn(336, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_MAGIC_TALENT),
            CardId::from(CARD_MARCH),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 6);
    }

    // Magic Talent powered WITH Red mana remaining -> offered alongside March in BoostTarget.
    {
        let (mut state, mut undo) = setup_solo_turn(337, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Red);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_MAGIC_TALENT),
            CardId::from(CARD_MARCH),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(
            boost_target_card_ids(&state),
            vec![CARD_MAGIC_TALENT, CARD_MARCH]
        );
    }

    // Mana Draw powered when the sole Source die is consumed by Concentration -> excluded, March auto-selects.
    {
        let (mut state, mut undo) = setup_solo_turn(338, Hero::Arythea);
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        state.source.dice = vec![SourceDie {
            id: SourceDieId::from(TEST_SOURCE_DIE_GREEN_ID),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: None,
        }];
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_MANA_DRAW),
            CardId::from(CARD_MARCH),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 6);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MANA_DRAW)]);
    }
}

// =============================================================================
// 4. Phase domination, One With The Land (#1766), In Need, and combat-only cards
// =============================================================================

#[test]
fn card_boost_preserves_one_with_the_land_and_filters_phase_dominated_targets() {
    // One With The Land + Tranquility in Combat Block: Tranquility excluded, OWTL auto-selects -> Fire Block 4.
    {
        let (mut state, mut undo) =
            setup_solo_combat(340, Hero::Braevalar, &[ENEMY_DIGGERS], CombatPhase::Block);
        let pos = state.players[0].position.unwrap();
        state.map.hexes.get_mut(&pos.key()).unwrap().terrain = Terrain::Plains;
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            CardId::from(CARD_TRANQUILITY),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);

        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.block, 4);
        assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 4);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_TRANQUILITY)]);
    }

    // One With The Land alone in Combat Attack: dominated -> Concentration powered NOT offered.
    {
        let (mut state, undo) = setup_solo_combat_attack_after_clean_block(341, Hero::Braevalar);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
        ];
        assert!(
            has_basic_card(&state, &undo, CARD_CONCENTRATION),
            "Concentration basic must remain legal in combat Attack"
        );
        assert!(
            !has_powered_card(&state, &undo, CARD_CONCENTRATION),
            "One With The Land must remain dominated in Attack phase"
        );
    }

    // In Need (Influence-only) in Combat Attack: excluded so Rage auto-selects (Attack 6).
    {
        let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(342, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_IN_NEED),
            CardId::from(CARD_RAGE),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_IN_NEED)]);
    }

    // Combat-only Rage outside combat: excluded so March auto-selects (Move 6) instead of leaking into BoostTarget.
    {
        let (mut state, mut undo) = setup_solo_turn(343, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_MARCH),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 6);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_RAGE)]);
    }
}

// =============================================================================
// 5. PvP combat parity (`state.combat == None`, `state.pvp_combat == Some(...)`)
// =============================================================================

fn setup_pvp_ranged_siege(seed: u32) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.source.dice.clear();
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == TEST_PVP_PLAYER_0_ID)
        .unwrap() as u32;
    for p in &mut state.players {
        p.pending = Default::default();
        p.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        p.deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_DETERMINATION)];
        p.pure_mana.clear();
        p.crystals = Default::default();
    }
    let origin = HexCoord::new(0, 0);
    let combat_hex = HexCoord::new(1, 0);
    for coord in [origin, combat_hex] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                enemies: Default::default(),
                rampaging_enemies: Default::default(),
                shield_tokens: Vec::new(),
                ruins_token: None,
            },
        );
    }
    state.players[0].last_move_from = Some(origin);
    state.players[0].position = Some(combat_hex);
    state.players[0].turn_move_history = vec![origin, combat_hex];
    state.players[1].position = Some(combat_hex);

    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::InitiatePvp {
            target_player_id: PlayerId::from(TEST_PVP_PLAYER_1_ID),
        },
    );
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &A::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
        epoch,
    )
    .expect("defender chooses Full");
    // Defender (player 1) acts first in PvP RangedSiege; end defender's window so player 0 acts.
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &A::EndCombatPhase, epoch)
        .expect("defender passes RangedSiege to aggressor");
    assert!(state.combat.is_none());
    assert!(state.pvp_combat.is_some());
    (state, undo)
}

#[test]
fn pvp_combat_card_boost_excludes_tranquility_and_power_of_crystals() {
    // 1. Tranquility alone in PvP RangedSiege -> Concentration basic IS offered (proving player 0
    //    is the active PvP actor), while Concentration powered is NOT offered.
    {
        let (mut state, undo) = setup_pvp_ranged_siege(350);
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_TRANQUILITY),
        ];
        let actions = legal_actions(&state, &undo);
        assert!(
            actions.iter().any(|a| matches!(
                a,
                A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
            )),
            "Concentration basic must be legal for active PvP player; actions={actions:?}"
        );
        assert!(
            !has_powered_card(&state, &undo, CARD_CONCENTRATION),
            "Concentration powered must NOT be offered in PvP combat with only Tranquility"
        );
    }

    // 2. Power of Crystals + Swiftness in PvP RangedSiege -> excludes Power of Crystals and auto-selects Swiftness.
    {
        let (mut state, mut undo) = setup_pvp_ranged_siege(351);
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_POWER_OF_CRYSTALS),
            CardId::from(CARD_SWIFTNESS),
        ];
        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
        assert_eq!(
            state.players[0].hand,
            vec![CardId::from(CARD_POWER_OF_CRYSTALS)]
        );
    }
}
