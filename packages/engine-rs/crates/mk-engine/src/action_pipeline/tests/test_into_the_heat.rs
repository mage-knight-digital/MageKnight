//! Regression tests for Into the Heat (`RuleOverride::UnitsCannotAbsorbDamage`, #1747).

use super::*;
use crate::combat_resolution;
use mk_data::cards::{CARD_BANNER_OF_FORTITUDE, CARD_INTO_THE_HEAT, CARD_WOUND};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::units::{UNIT_GUARDIAN_GOLEMS, UNIT_PEASANTS, UNIT_SHOCKTROOPS, UNIT_THUGS};
use mk_types::ids::{ModifierId, UnitInstanceId};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};

const INST_PEASANTS: &str = "unit_peasants";
const INST_PEASANTS_ALLY: &str = "unit_peasants_ally";
const INST_SHOCKTROOPS: &str = "unit_shocktroops";
const INST_THUGS: &str = "unit_thugs";
const INST_GOLEMS: &str = "unit_golems";
const INST_BONDS: &str = "unit_bonds";
const ENEMY_INST_0: &str = "enemy_0";
const ENEMY_INST_1: &str = "enemy_1";
const MOD_UNITS_NO_ABSORB: &str = "mod_into_the_heat_test";

fn push_units_cannot_absorb_modifier(state: &mut GameState, player_idx: usize) {
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_UNITS_NO_ABSORB),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_INTO_THE_HEAT),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::UnitsCannotAbsorbDamage,
        },
        created_at_round: state.round,
        created_by_player_id: pid,
    });
}

fn play_into_the_heat_basic(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    apply_enumerated_for(state, undo, player_idx, |a| {
        matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_INTO_THE_HEAT
        )
    });
}

#[test]
fn into_the_heat_basic_gives_unit_bonus_blocks_assignment_and_rejects_direct_assign() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    state.players[0].hand = vec![CardId::from(CARD_INTO_THE_HEAT)];
    state.players[0]
        .units
        .push(make_unit(INST_PEASANTS, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    play_into_the_heat_basic(&mut state, &mut undo, 0);

    // Activate Peasants Block (base 2P + 2 from Into the Heat basic = 4P).
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 }
                if unit_instance_id.as_str() == INST_PEASANTS
        )
    });
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 4);

    // End Block phase without assigning the block -> unblocked damage auto-assigns to hero.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EndCombatPhase)
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "AssignDamageToUnit must not be legal under Into the Heat, got {:?}",
        legal.actions
    );
    assert!(
        state.combat.as_ref().unwrap().enemies[0].damage_assigned,
        "unblocked damage must auto-assign to hero when UnitsCannotAbsorbDamage blocks the only unit"
    );
    assert!(
        !state.players[0].units[0].wounded,
        "Peasants must remain unwounded under Into the Heat"
    );
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "Hero must receive the unblocked wounds"
    );

    // Verify direct AssignDamageToUnit returns Err with specific message and does not mutate state or undo.
    let mut direct_state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut direct_undo = UndoStack::new();
    direct_state.players[0]
        .units
        .push(make_unit(INST_PEASANTS, UNIT_PEASANTS, 1, false));
    direct_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    push_units_cannot_absorb_modifier(&mut direct_state, 0);
    let before = direct_state.clone();
    let undo_len_before = direct_undo.depth();

    let err = apply_legal_action(
        &mut direct_state,
        &mut direct_undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(INST_PEASANTS),
        },
        before.action_epoch,
    )
    .unwrap_err();
    assert!(
        format!("{err:?}").contains("units cannot absorb damage"),
        "expected specific UnitsCannotAbsorbDamage error, got {err:?}"
    );
    assert_eq!(direct_state.action_epoch, before.action_epoch);
    assert!(!direct_state.players[0].units[0].wounded);
    assert!(!direct_state.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert_eq!(direct_undo.depth(), undo_len_before);
}

#[test]
fn into_the_heat_powered_gives_unit_bonus_and_blocks_assignment() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    state.players[0].hand = vec![CardId::from(CARD_INTO_THE_HEAT)];
    state.players[0].crystals.red = 1;
    state.players[0]
        .units
        .push(make_unit(INST_PEASANTS, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_INTO_THE_HEAT
        )
    });
    while state.players[0].pending.has_active() {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveChoice { choice_index: 0 })
        });
    }

    // Activate Peasants Block (base 2P + 3 from Into the Heat powered = 5P).
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 }
                if unit_instance_id.as_str() == INST_PEASANTS
        )
    });
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 5);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EndCombatPhase)
    });

    assert!(state.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(!state.players[0].units[0].wounded);
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND)
    );
}

#[test]
fn into_the_heat_overrides_shocktroops_taunt_without_deadlock() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0]
        .units
        .push(make_unit(INST_SHOCKTROOPS, UNIT_SHOCKTROOPS, 2, false));
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::AssignDamage;
        combat
            .damage_redirects
            .insert(ENEMY_INST_0.to_string(), INST_SHOCKTROOPS.to_string());
    }
    push_units_cannot_absorb_modifier(&mut state, 0);

    let combat = state.combat.as_ref().unwrap();
    let player = &state.players[0];
    let attack = combat_resolution::unassigned_attacks(combat, &player.id, &state.active_modifiers)
        .next()
        .unwrap()
        .2;
    let options = combat_resolution::damage_assignment_options(
        combat,
        player,
        &combat.enemies[0],
        &attack,
        &state.active_modifiers,
    );
    assert!(options.hero_allowed, "Taunt must fall back to hero under Into the Heat");
    assert!(
        options.forced_unit_id.is_none(),
        "forced_unit_id must be None under Into the Heat"
    );
    assert!(options.eligible_unit_ids.is_empty());

    let events = super::combat_actions::apply_auto_damage(&mut state, 0, None).unwrap();
    assert!(!events.is_empty());
    assert!(state.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(!state.players[0].units[0].wounded);
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND)
    );
}

#[test]
fn into_the_heat_blocks_unpaid_thugs_payment_and_auto_assigns() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    state.players[0].hand = vec![CardId::from(CARD_INTO_THE_HEAT)];
    state.players[0].influence_points = mk_data::units::THUGS_DAMAGE_INFLUENCE_COST;
    state.players[0]
        .units
        .push(make_unit(INST_THUGS, UNIT_THUGS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    play_into_the_heat_basic(&mut state, &mut undo, 0);
    assert!(
        !combat_resolution::has_payable_thugs_for_pending_damage(&state, 0),
        "unpaid Thugs must not be payable under Into the Heat"
    );

    // Block -> AssignDamage must auto-assign to hero without entering interactive Thugs prompt.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EndCombatPhase)
    });
    assert!(state.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(!state.players[0].units[0].wounded);
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND)
    );

    // Also verify PayThugsDamageInfluence is neither enumerated nor accepted in AssignDamage.
    let mut assign_state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut assign_undo = UndoStack::new();
    assign_state.players[0].influence_points = mk_data::units::THUGS_DAMAGE_INFLUENCE_COST;
    assign_state.players[0]
        .units
        .push(make_unit(INST_THUGS, UNIT_THUGS, 1, false));
    assign_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    push_units_cannot_absorb_modifier(&mut assign_state, 0);

    let legal = enumerate_legal_actions_with_undo(&assign_state, 0, &assign_undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayThugsDamageInfluence { .. })),
        "PayThugsDamageInfluence must not be enumerated under Into the Heat, got {:?}",
        legal.actions
    );
    let epoch_before = assign_state.action_epoch;
    let influence_before = assign_state.players[0].influence_points;
    let undo_len_before = assign_undo.depth();
    let err = apply_legal_action(
        &mut assign_state,
        &mut assign_undo,
        0,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from(INST_THUGS),
        },
        epoch_before,
    )
    .unwrap_err();
    assert!(
        format!("{err:?}").contains("units cannot absorb damage"),
        "expected UnitsCannotAbsorbDamage error for Thugs payment, got {err:?}"
    );
    assert_eq!(assign_state.action_epoch, epoch_before);
    assert_eq!(assign_state.players[0].influence_points, influence_before);
    assert_eq!(assign_undo.depth(), undo_len_before);
}

#[test]
fn into_the_heat_blocks_resistant_fortitude_and_bonds_of_loyalty_units() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let undo = UndoStack::new();
    state.players[0]
        .units
        .push(make_unit(INST_GOLEMS, UNIT_GUARDIAN_GOLEMS, 2, false));
    state.players[0]
        .units
        .push(make_unit(INST_PEASANTS, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(INST_BONDS, UNIT_PEASANTS, 1, false));
    state.players[0]
        .attached_banners
        .push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: UnitInstanceId::from(INST_PEASANTS),
            is_used_this_round: false,
        });
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(UnitInstanceId::from(INST_BONDS));
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::AssignDamage;
        combat.units_allowed = false; // only Bonds unit would normally be allowed
    }
    push_units_cannot_absorb_modifier(&mut state, 0);

    // Even when units_allowed is true, Guardian Golems (Physical Resistance) and Banner of Fortitude are blocked.
    state.combat.as_mut().unwrap().units_allowed = true;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "Guardian Golems, Banner of Fortitude, and Bonds of Loyalty units must all be blocked: {:?}",
        legal.actions
    );

    // And when units_allowed is false (Dungeon/Tomb), Bonds of Loyalty unit is still blocked.
    state.combat.as_mut().unwrap().units_allowed = false;
    let legal_bonds = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_bonds
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "Bonds of Loyalty unit must be blocked when units_allowed is false: {:?}",
        legal_bonds.actions
    );
}

#[test]
fn into_the_heat_is_isolated_to_casting_player_in_cooperative_assault() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_INTO_THE_HEAT)];
    state.players[0]
        .units
        .push(make_unit(INST_PEASANTS, UNIT_PEASANTS, 1, false));
    state.players[1]
        .units
        .push(make_unit(INST_PEASANTS_ALLY, UNIT_PEASANTS, 1, false));

    let mut assignments = std::collections::BTreeMap::new();
    assignments.insert(
        state.players[0].id.as_str().to_string(),
        vec![ENEMY_INST_0.to_string()],
    );
    assignments.insert(
        state.players[1].id.as_str().to_string(),
        vec![ENEMY_INST_1.to_string()],
    );
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        combat_context: CombatContext::CooperativeAssault,
        enemies: vec![
            crate::combat::build_combat_enemy(
                CombatInstanceId::from(ENEMY_INST_0),
                mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
                1,
                true,
                None,
                CombatEnemyOrigin::default(),
            ),
            crate::combat::build_combat_enemy(
                CombatInstanceId::from(ENEMY_INST_1),
                mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
                1,
                true,
                None,
                CombatEnemyOrigin::default(),
            ),
        ],
        enemy_assignments: Some(assignments),
        cooperative_participants: vec![state.players[0].id.clone(), state.players[1].id.clone()],
        active_cooperative_participant_idx: Some(0),
        ..CombatState::default()
    }));

    let mut undo = UndoStack::new();
    play_into_the_heat_basic(&mut state, &mut undo, 0);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let legal_p0 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_p0
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "Player 0 must not assign damage to their own unit after playing Into the Heat"
    );

    // Switch active cooperative participant to Player 1 (ally in same combat).
    state.combat.as_mut().unwrap().active_cooperative_participant_idx = Some(1);
    let legal_p1 = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        legal_p1.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignDamageToUnit { unit_instance_id, .. }
                if unit_instance_id.as_str() == INST_PEASANTS_ALLY
        )),
        "Player 1 ally must still be allowed to assign damage to their own unit, got {:?}",
        legal_p1.actions
    );
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::AssignDamageToUnit { unit_instance_id, .. }
                if unit_instance_id.as_str() == INST_PEASANTS_ALLY
        )
    });
    assert!(state.players[1].units[0].wounded);
}

#[test]
fn into_the_heat_undo_restores_assignment_and_persists_across_same_turn_combat() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    state.players[0].hand = vec![CardId::from(CARD_INTO_THE_HEAT)];
    state.players[0]
        .units
        .push(make_unit(INST_PEASANTS, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    play_into_the_heat_basic(&mut state, &mut undo, 0);

    // Undo restores AssignDamageToUnit legality.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::Undo));
    assert!(!combat_resolution::units_cannot_absorb_damage(
        &state.active_modifiers,
        &state.players[0].id
    ));
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let legal_after_undo = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_after_undo.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
            if unit_instance_id.as_str() == INST_PEASANTS
    )));

    // Re-play Into the Heat and expire Combat modifiers -> UnitCombatBonus ends,
    // UnitsCannotAbsorbDamage persists into a second combat on the same turn.
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    play_into_the_heat_basic(&mut state, &mut undo, 0);
    crate::modifiers::expire_modifiers_combat(&mut state.active_modifiers);
    assert!(
        combat_resolution::units_cannot_absorb_damage(
            &state.active_modifiers,
            &state.players[0].id
        ),
        "UnitsCannotAbsorbDamage must persist after Combat expiry (duration = Turn)"
    );
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::UnitCombatBonus { .. })),
        "UnitCombatBonus must expire at end of combat"
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let legal_second_combat = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_second_combat
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "second combat on the same turn must still block unit damage assignment"
    );

    // Expiring Turn modifiers restores unit damage assignment on the next turn.
    let pid = state.players[0].id.clone();
    crate::modifiers::expire_modifiers_turn_end(&mut state.active_modifiers, &pid);
    assert!(!combat_resolution::units_cannot_absorb_damage(
        &state.active_modifiers,
        &pid
    ));
    let legal_next_turn = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_next_turn.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
            if unit_instance_id.as_str() == INST_PEASANTS
    )));
}

#[test]
fn units_cannot_absorb_damage_has_explicit_describe_label() {
    let effect = ModifierEffect::RuleOverride {
        rule: RuleOverride::UnitsCannotAbsorbDamage,
    };
    assert_eq!(
        effect.describe().as_deref(),
        Some("Units cannot absorb damage")
    );
}
