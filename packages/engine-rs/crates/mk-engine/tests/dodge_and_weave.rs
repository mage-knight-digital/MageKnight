//! Integration tests for *Dodge and Weave* enemy attack reduction and conditional Attack-phase bonus.

use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_DODGE_AND_WEAVE, CARD_MARCH, CARD_MAXIMAL_EFFECT,
};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_DRAGON_SUMMONER, ENEMY_HYDRA, ENEMY_PROWLERS, ENEMY_SHADOW,
};
use mk_data::units::UNIT_PEASANTS;
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::choice_description::describe_pending;
use mk_engine::combat_resolution::{
    effective_enemy_armor, effective_enemy_attack, enemy_definition,
};
use mk_engine::effect_queue::EffectQueue;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_solo_game, create_two_player_game};
use mk_engine::undo::UndoStack;
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, CombatContext, CombatPhase, Hero, ManaColor,
    PvpCombatPhase, PvpSubPhase, RoundPhase, TimeOfDay, UnitState,
};
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, ModifierId, SkillId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{ActivePending, ChoiceResolution, EffectMode};
use mk_types::state::{
    CombatEnemy, CombatState, ElementalValues, GameState, ManaToken, ManaTokenSource,
    PlayerFlags, PlayerUnit, PvpPendingAttack, PvpUnitContribution, VOLKARE_COMBAT_INSTANCE_ID,
};

fn make_enemy(instance_id: &str, enemy_id: &str, attack_count: usize) -> CombatEnemy {
    CombatEnemy {
        instance_id: CombatInstanceId::from(instance_id),
        enemy_id: EnemyId::from(enemy_id),
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest: false,
        summoned_by_instance_id: None,
        is_summoner_hidden: false,
        attacks_blocked: vec![false; attack_count],
        attacks_damage_assigned: vec![false; attack_count],
        attacks_cancelled: vec![false; attack_count],
        origin: Default::default(),
    }
}

fn setup_solo_combat(phase: CombatPhase, enemies: Vec<CombatEnemy>) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;
    state.players[0].hand = vec![CardId::from(CARD_DODGE_AND_WEAVE)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.players[0].move_points = 0;
    state.players[0].combat_accumulator = Default::default();
    state.source.dice.clear();
    state.combat = Some(Box::new(CombatState {
        phase,
        enemies,
        ..CombatState::default()
    }));
    let undo = UndoStack::new();
    (state, undo)
}

fn give_white_mana(state: &mut GameState, player_idx: usize) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn advance_to_attack(state: &mut GameState, undo: &mut UndoStack) {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
}

#[test]
fn dodge_and_weave_basic_reduces_attack_and_grants_attack_1_in_attack_phase() {
    // Prowlers has a single Physical attack of 4.
    let (mut state, mut undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);

    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
        },
        epoch,
    )
    .expect("Dodge and Weave basic should be playable in Block");

    assert_eq!(state.players[0].move_points, 0, "must not grant Move");
    assert_eq!(
        state.players[0].combat_accumulator.block, 0,
        "must not grant Block"
    );
    let combat = state.combat.as_ref().unwrap();
    let enemy = &combat.enemies[0];
    let def = enemy_definition(enemy).unwrap();
    let eff = effective_enemy_attack(
        combat,
        enemy,
        def,
        0,
        &state.active_modifiers,
        &state.players[0].id,
    );
    assert_eq!(eff.damage, 2, "Prowlers Attack 4 should be reduced to 2");

    // Block remaining 2 damage so hero takes 0 wounds before Attack phase.
    state.players[0].combat_accumulator.block = 2;
    state.players[0].combat_accumulator.block_elements.physical = 2;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("e1"),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    advance_to_attack(&mut state, &mut undo);

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 1);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.physical,
        1
    );
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            ModifierEffect::DodgeAndWeaveAttackBonus { .. }
        )),
        "bonus modifier must be consumed at AssignDamage -> Attack"
    );
}

#[test]
fn dodge_and_weave_powered_zeroes_elusive_arcane_immune_shadow_and_marks_blocked() {
    // Shadow: Attack 4 ColdFire, Elusive (armor 4 blocked / 8 unblocked), ArcaneImmunity.
    let (mut state, mut undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("shadow_1", ENEMY_SHADOW, 1)]);
    give_white_mana(&mut state, 0);

    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .expect("Powered Dodge and Weave should auto-apply twice on single Shadow");

    assert!(
        state.players[0].pending.active.is_none(),
        "single Attack-4 target must auto-apply both -2 reductions without prompting"
    );
    let combat = state.combat.as_ref().unwrap();
    let shadow = &combat.enemies[0];
    let def = enemy_definition(shadow).unwrap();
    let eff = effective_enemy_attack(
        combat,
        shadow,
        def,
        0,
        &state.active_modifiers,
        &state.players[0].id,
    );
    assert_eq!(eff.damage, 0, "Shadow attack must bypass ArcaneImmunity and drop to 0");
    assert!(eff.reduced_to_zero);

    // Block -> AssignDamage marks zeroed attack blocked, lowering Elusive armor 8 -> 4.
    advance_to_attack(&mut state, &mut undo);
    let combat = state.combat.as_ref().unwrap();
    let shadow = &combat.enemies[0];
    assert!(shadow.attacks_blocked[0], "zeroed attack must count as blocked");
    assert!(shadow.is_blocked);
    let def = enemy_definition(shadow).unwrap();
    assert_eq!(
        effective_enemy_armor(
            combat,
            shadow,
            def,
            &state.active_modifiers,
            &state.players[0].id,
            0,
        ),
        4,
        "Elusive Shadow armor should drop from 8 to 4 once zeroed attack counts as blocked"
    );
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.physical,
        2
    );
}

#[test]
fn dodge_and_weave_powered_hydra_splits_across_attacks_and_two_enemies_stack_or_split() {
    // 1. Hydra (3 attacks of 2 each): Pick 1 zeroes Attack 0 -> Pick 2 omits Attack 0!
    let (mut state, mut undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("h1", ENEMY_HYDRA, 3)]);
    give_white_mana(&mut state, 0);

    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();

    match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::DodgeAndWeaveAttackTarget { targets, remaining } => {
                assert_eq!(*remaining, 2);
                assert_eq!(targets.len(), 3);
                assert_eq!(
                    describe_pending(
                        state.players[0].pending.active.as_ref().unwrap(),
                        &state.players[0],
                        &state,
                    )
                    .options[1]
                        .label,
                    "Attack -2: Hydra (attack 2)"
                );
            }
            other => panic!("expected DodgeAndWeaveAttackTarget, got {other:?}"),
        },
        other => panic!("expected pending choice, got {other:?}"),
    }

    // Pick attack 0 -> zeroes attack 0, Pick 2 must only offer attacks 1 and 2.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::DodgeAndWeaveAttackTarget { targets, remaining } => {
                assert_eq!(*remaining, 1);
                assert_eq!(
                    targets,
                    &vec![("h1".to_string(), 1), ("h1".to_string(), 2)]
                );
            }
            other => panic!("expected second DodgeAndWeaveAttackTarget, got {other:?}"),
        },
        other => panic!("expected second pending choice, got {other:?}"),
    }

    // Verify Undo restores the first prompt cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::DodgeAndWeaveAttackTarget { targets, remaining } => {
                assert_eq!(*remaining, 2);
                assert_eq!(targets.len(), 3);
            }
            other => panic!("expected restored DodgeAndWeaveAttackTarget, got {other:?}"),
        },
        other => panic!("expected restored pending choice, got {other:?}"),
    }

    // Re-pick attack 0 then attack 1 (index 0 in remaining list).
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());

    let combat = state.combat.as_ref().unwrap();
    let hydra = &combat.enemies[0];
    let def = enemy_definition(hydra).unwrap();
    assert_eq!(
        effective_enemy_attack(combat, hydra, def, 0, &state.active_modifiers, &state.players[0].id).damage,
        0
    );
    assert_eq!(
        effective_enemy_attack(combat, hydra, def, 1, &state.active_modifiers, &state.players[0].id).damage,
        0
    );
    assert_eq!(
        effective_enemy_attack(combat, hydra, def, 2, &state.active_modifiers, &state.players[0].id).damage,
        2
    );

    // 2. Two enemies (Prowlers Attack 4 + Diggers Attack 3): stacking twice on Prowlers zeroes it.
    let (mut two_stack, mut undo_s) = setup_solo_combat(
        CombatPhase::Block,
        vec![
            make_enemy("p1", ENEMY_PROWLERS, 1),
            make_enemy("d1", ENEMY_DIGGERS, 1),
        ],
    );
    give_white_mana(&mut two_stack, 0);
    let epoch = two_stack.action_epoch;
    apply_checked_action(
        &mut two_stack,
        &mut undo_s,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    let epoch = two_stack.action_epoch;
    apply_checked_action(
        &mut two_stack,
        &mut undo_s,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = two_stack.action_epoch;
    apply_checked_action(
        &mut two_stack,
        &mut undo_s,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let c = two_stack.combat.as_ref().unwrap();
    let p = &c.enemies[0];
    let d = &c.enemies[1];
    assert_eq!(
        effective_enemy_attack(c, p, enemy_definition(p).unwrap(), 0, &two_stack.active_modifiers, &two_stack.players[0].id).damage,
        0
    );
    assert_eq!(
        effective_enemy_attack(c, d, enemy_definition(d).unwrap(), 0, &two_stack.active_modifiers, &two_stack.players[0].id).damage,
        3
    );

    // 3. Same two enemies: split -2 / -2 across Prowlers and Diggers.
    let (mut two_split, mut undo_sp) = setup_solo_combat(
        CombatPhase::Block,
        vec![
            make_enemy("p1", ENEMY_PROWLERS, 1),
            make_enemy("d1", ENEMY_DIGGERS, 1),
        ],
    );
    give_white_mana(&mut two_split, 0);
    let epoch = two_split.action_epoch;
    apply_checked_action(
        &mut two_split,
        &mut undo_sp,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    let epoch = two_split.action_epoch;
    apply_checked_action(
        &mut two_split,
        &mut undo_sp,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = two_split.action_epoch;
    apply_checked_action(
        &mut two_split,
        &mut undo_sp,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    let c = two_split.combat.as_ref().unwrap();
    let p = &c.enemies[0];
    let d = &c.enemies[1];
    assert_eq!(
        effective_enemy_attack(c, p, enemy_definition(p).unwrap(), 0, &two_split.active_modifiers, &two_split.players[0].id).damage,
        2
    );
    assert_eq!(
        effective_enemy_attack(c, d, enemy_definition(d).unwrap(), 0, &two_split.active_modifiers, &two_split.players[0].id).damage,
        1
    );
}

#[test]
fn dodge_and_weave_wound_condition_boundary_matrix() {
    // 1. Pre-combat wound earlier in the same turn -> bonus STILL FIRES.
    let (mut pre_combat, mut undo) =
        setup_solo_combat(CombatPhase::Attack, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    pre_combat.players[0].wounds_received_this_turn.hand = 1;
    let epoch = pre_combat.action_epoch;
    apply_checked_action(
        &mut pre_combat,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(pre_combat.players[0].combat_accumulator.attack.normal, 1);

    // 2. Unit absorbs damage (0 hero wounds to hand) -> bonus STILL FIRES.
    let (mut unit_absorb, mut undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    unit_absorb.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u1"),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let epoch = unit_absorb.action_epoch;
    apply_checked_action(
        &mut unit_absorb,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
        },
        epoch,
    )
    .unwrap();
    let epoch = unit_absorb.action_epoch;
    apply_legal_action(&mut unit_absorb, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = unit_absorb.action_epoch;
    apply_legal_action(
        &mut unit_absorb,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from("u1"),
        },
        epoch,
    )
    .unwrap();
    let epoch = unit_absorb.action_epoch;
    apply_legal_action(&mut unit_absorb, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(unit_absorb.players[0].combat_accumulator.attack.normal, 1);

    // 3. Wound prevented by Mist Form powered (WOUND_IMMUNITY_ACTIVE) & Cloak of Shielding -> STILL FIRES.
    for use_cloak in [false, true] {
        let (mut prevented, mut undo) =
            setup_solo_combat(CombatPhase::Block, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
        if use_cloak {
            let pid = prevented.players[0].id.clone();
            prevented.active_modifiers.push(ActiveModifier {
                id: ModifierId::from("cloak_test"),
                source: ModifierSource::Skill {
                    skill_id: SkillId::from("cloak"),
                    player_id: pid.clone(),
                },
                duration: ModifierDuration::Combat,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::IgnoreNextWound,
                created_at_round: 1,
                created_by_player_id: pid,
            });
        } else {
            prevented.players[0]
                .flags
                .insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        }
        let mut q = EffectQueue::new();
        q.push(CardEffect::TakeWound, None);
        q.drain(&mut prevented, 0);
        let pid = prevented.players[0].id.clone();
        assert!(!prevented.combat.as_ref().unwrap().took_hand_wound_before_attack(&pid));

        let epoch = prevented.action_epoch;
        apply_checked_action(
            &mut prevented,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            },
            epoch,
        )
        .unwrap();
        prevented.players[0].combat_accumulator.block = 2;
        prevented.players[0].combat_accumulator.block_elements.physical = 2;
        let epoch = prevented.action_epoch;
        apply_legal_action(
            &mut prevented,
            &mut undo,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from("e1"),
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
        advance_to_attack(&mut prevented, &mut undo);
        assert_eq!(prevented.players[0].combat_accumulator.attack.normal, 1);
    }

    // 4. Blood of Ancients powered wound sent to discard during Block -> STILL FIRES.
    //    Also verify Blood of Ancients basic (wound to hand) DOES suppress without Knockout.
    let (mut boa_discard, mut undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    boa_discard.offers.advanced_actions = vec![CardId::from(CARD_MARCH)];
    boa_discard.players[0].hand = vec![
        CardId::from(CARD_BLOOD_OF_ANCIENTS),
        CardId::from(CARD_DODGE_AND_WEAVE),
    ];
    boa_discard.players[0].pending.active = Some(ActivePending::Choice(mk_types::pending::PendingChoice {
        card_id: Some(CardId::from(CARD_BLOOD_OF_ANCIENTS)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 2],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::BloodPoweredWoundSelect,
    }));
    // Choice 1 = wound to discard.
    let epoch = boa_discard.action_epoch;
    apply_checked_action(
        &mut boa_discard,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    let pid = boa_discard.players[0].id.clone();
    assert!(!boa_discard.combat.as_ref().unwrap().took_hand_wound_before_attack(&pid));

    let (mut boa_basic, _undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    boa_basic.offers.advanced_actions.clear();
    let mut q = EffectQueue::new();
    q.push(CardEffect::BloodOfAncientsBasic, None);
    q.drain(&mut boa_basic, 0);
    let pid = boa_basic.players[0].id.clone();
    assert_eq!(boa_basic.combat.as_ref().unwrap().wounds_to_hand_for_player(&pid), 0);
    assert!(
        boa_basic
            .combat
            .as_ref()
            .unwrap()
            .non_enemy_wounds_to_hand_pre_attack
            .contains(&pid)
    );
    assert!(boa_basic.combat.as_ref().unwrap().took_hand_wound_before_attack(&pid));
    assert!(!boa_basic.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));

    // 5. Self-inflicted hand wound during Block (TakeWound / Blood of Ancients basic) ->
    //    suppresses Dodge and Weave bonus AND does NOT trigger Knockout / wounds_to_hand_by_player.
    let (mut self_wound, mut undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    let mut q = EffectQueue::new();
    q.push(CardEffect::TakeWound, None);
    q.drain(&mut self_wound, 0);
    let pid = self_wound.players[0].id.clone();
    assert_eq!(self_wound.combat.as_ref().unwrap().wounds_to_hand_for_player(&pid), 0);
    assert!(
        self_wound
            .combat
            .as_ref()
            .unwrap()
            .non_enemy_wounds_to_hand_pre_attack
            .contains(&pid)
    );
    assert!(!self_wound.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));

    let epoch = self_wound.action_epoch;
    apply_checked_action(
        &mut self_wound,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
        },
        epoch,
    )
    .unwrap();
    self_wound.players[0].combat_accumulator.block = 2;
    self_wound.players[0].combat_accumulator.block_elements.physical = 2;
    let epoch = self_wound.action_epoch;
    apply_legal_action(
        &mut self_wound,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("e1"),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    advance_to_attack(&mut self_wound, &mut undo);
    assert_eq!(
        self_wound.players[0].combat_accumulator.attack.normal, 0,
        "self-inflicted hand wound during Block must suppress Dodge and Weave Attack bonus"
    );

    // 6. Blood Rage wound (TakeWound) taken during Attack phase -> does NOT record pre-attack
    //    wound and Dodge and Weave played afterwards still grants Attack 1!
    let (mut attack_wound, mut undo) =
        setup_solo_combat(CombatPhase::Attack, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    let mut q = EffectQueue::new();
    q.push(CardEffect::TakeWound, None);
    q.drain(&mut attack_wound, 0);
    let pid = attack_wound.players[0].id.clone();
    assert!(!attack_wound.combat.as_ref().unwrap().took_hand_wound_before_attack(&pid));
    let epoch = attack_wound.action_epoch;
    apply_checked_action(
        &mut attack_wound,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(attack_wound.players[0].combat_accumulator.attack.normal, 1);
}

#[test]
fn dodge_and_weave_excludes_volkare_summoner_and_gates_phases() {
    // 1. Outside combat: unplayable.
    let mut outside = create_solo_game(42, Hero::Tovak);
    outside.round_phase = RoundPhase::PlayerTurns;
    outside.players[0].hand = vec![CardId::from(CARD_DODGE_AND_WEAVE)];
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&outside, 0, &undo);
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE
    )));

    // 2. AssignDamage: unplayable.
    let (assign_state, undo) = setup_solo_combat(
        CombatPhase::AssignDamage,
        vec![make_enemy("e1", ENEMY_PROWLERS, 1)],
    );
    let legal = enumerate_legal_actions_with_undo(&assign_state, 0, &undo);
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE
    )));

    // 3. Volkare-only & summoner-only in Block: still playable (for bonus), attack untouched.
    let mut volkare = make_enemy(VOLKARE_COMBAT_INSTANCE_ID, ENEMY_DRAGON_SUMMONER, 1);
    volkare.origin = mk_types::state::CombatEnemyOrigin::VolkarePersonal {
        die_color: ManaColor::Red,
    };
    let (mut vk_state, mut undo) = setup_solo_combat(CombatPhase::Block, vec![volkare]);
    vk_state.combat.as_mut().unwrap().combat_context = CombatContext::Volkare;
    let epoch = vk_state.action_epoch;
    apply_checked_action(
        &mut vk_state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
        },
        epoch,
    )
    .expect("playable in Block for conditional bonus even when only Volkare is present");
    assert!(vk_state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::DodgeAndWeaveAttackBonus { amount: 1 }
    )));
    assert!(
        !vk_state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            ModifierEffect::EnemyStat { .. }
        )),
        "Volkare must not receive EnemyStat reduction"
    );

    // 4. Attack phase after pre-attack wound: unplayable.
    let (mut wounded_attack, undo) =
        setup_solo_combat(CombatPhase::Attack, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    let pid = wounded_attack.players[0].id.clone();
    wounded_attack
        .combat
        .as_mut()
        .unwrap()
        .non_enemy_wounds_to_hand_pre_attack
        .insert(pid);
    let legal = enumerate_legal_actions_with_undo(&wounded_attack, 0, &undo);
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE
    )));
}

#[test]
fn dodge_and_weave_maximal_effect_stacks_and_clears_once() {
    let (mut state, mut undo) =
        setup_solo_combat(CombatPhase::Block, vec![make_enemy("e1", ENEMY_PROWLERS, 1)]);
    state.players[0].hand = vec![
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_DODGE_AND_WEAVE),
    ];
    let mut q = EffectQueue::new();
    q.push(
        CardEffect::DodgeAndWeave {
            mode: EffectMode::Basic,
        },
        Some(CardId::from(CARD_MAXIMAL_EFFECT)),
    );
    q.push(
        CardEffect::DodgeAndWeave {
            mode: EffectMode::Basic,
        },
        Some(CardId::from(CARD_MAXIMAL_EFFECT)),
    );
    q.drain_with_undo(&mut state, 0, Some(&mut undo));

    let combat = state.combat.as_ref().unwrap();
    let e = &combat.enemies[0];
    assert_eq!(
        effective_enemy_attack(combat, e, enemy_definition(e).unwrap(), 0, &state.active_modifiers, &state.players[0].id).damage,
        0,
        "two stacked Dodge and Weave basics should reduce Attack 4 to 0"
    );
    advance_to_attack(&mut state, &mut undo);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal, 2,
        "both DodgeAndWeaveAttackBonus modifiers should sum to +2 Melee Attack"
    );
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::DodgeAndWeaveAttackBonus { .. }
    )));
}

#[test]
fn dodge_and_weave_pvp_reduces_unit_and_hero_attacks_and_grants_melee_bonus() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let combat_hex = state.players[1].position.unwrap();
    mk_engine::pvp::enter_pvp_combat(&mut state, 0, 1, combat_hex, None, false);

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let unit_uid = UnitInstanceId::from("p0_u1");
    state.players[0].units.push(PlayerUnit {
        instance_id: unit_uid.clone(),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Spent,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let pvp = state.pvp_combat.as_deref_mut().unwrap();
    pvp.phase = PvpCombatPhase::RangedSiege;
    pvp.sub_phase = PvpSubPhase::Block;
    pvp.current_attacker_id = Some(p0_id);
    pvp.pending_attack = Some(PvpPendingAttack {
        elements: ElementalValues {
            physical: 6,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        },
        total_attack: 6,
        remaining_damage: 6,
        block_applied: 0,
        is_melee: false,
        attacking_unit_ids: vec![unit_uid.clone()],
        contributions: vec![PvpUnitContribution {
            unit_instance_id: unit_uid,
            elements: ElementalValues {
                physical: 2,
                fire: 0,
                ice: 0,
                cold_fire: 0,
            },
            prevented: false,
        }],
        hero_contributed: true,
        taunt_redirect_unit_id: None,
        mana_spent: 0,
    });

    state.source.dice.clear();
    state.players[1].pure_mana.clear();
    state.players[1].crystals = Default::default();
    state.players[1].hand = vec![CardId::from(CARD_DODGE_AND_WEAVE)];
    give_white_mana(&mut state, 1);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();

    // Two targets: unit (2) and hero attack (4). Verify hero label and pick unit (0).
    let pending_desc = describe_pending(
        state.players[1].pending.active.as_ref().unwrap(),
        &state.players[1],
        &state,
    );
    assert_eq!(pending_desc.options[1].label, "Attack -2: Opponent Attack");
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(state.players[1].pending.active.is_none());
    let pending = state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap();
    assert_eq!(pending.contributions[0].elements.total(), 0);
    assert_eq!(pending.total_attack, 2, "6 total - 2 unit - 2 hero = 2");

    // Serde round-trip check.
    let json = serde_json::to_string(&state).unwrap();
    let restored: GameState = serde_json::from_str(&json).unwrap();
    assert!(!restored.pvp_combat.as_ref().unwrap().took_hand_wound_before_attack(&p1_id));

    // Self-inflicted wound in PvP Block suppresses Attack bonus without Knockout.
    let mut wounded_pvp = state.clone();
    let mut q = EffectQueue::new();
    q.push(CardEffect::TakeWound, None);
    q.drain(&mut wounded_pvp, 1);
    assert_eq!(
        wounded_pvp.pvp_combat.as_ref().unwrap().wounds_to_hand_by_player.get(&p1_id),
        None
    );
    assert!(
        wounded_pvp
            .pvp_combat
            .as_ref()
            .unwrap()
            .non_enemy_wounds_to_hand_pre_attack
            .contains(&p1_id)
    );
    mk_engine::pvp::cancel_current_pvp_attack(&mut wounded_pvp);
    wounded_pvp.pvp_combat.as_mut().unwrap().phase = PvpCombatPhase::Melee;
    mk_engine::pvp::cancel_current_pvp_attack(&mut wounded_pvp);
    assert_eq!(wounded_pvp.players[1].combat_accumulator.attack.normal, 0);

    // Clean PvP transition grants Attack 2 Physical Melee when entering Melee Attack.
    state.pvp_combat.as_mut().unwrap().phase = PvpCombatPhase::Melee;
    mk_engine::pvp::cancel_current_pvp_attack(&mut state);
    assert_eq!(state.players[1].combat_accumulator.attack.normal, 2);
    assert_eq!(
        state.players[1].combat_accumulator.attack.normal_elements.physical,
        2
    );
}
