use super::*;
use mk_data::cards::CARD_MARCH;
use mk_data::enemies::{ENEMY_MEDUSA, ENEMY_PROWLERS};
use mk_data::units::UNIT_PEASANTS;

// =========================================================================
// Roster event synthesis keyed by unit instance identity (#1252)
// =========================================================================

use mk_types::events::GameEvent;
use mk_types::ids::{UnitId, UnitInstanceId};

const FIRST_PEASANT: &str = "unit_0";
const SECOND_PEASANT: &str = "unit_1";

fn peasant(instance_id: &str, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: UnitInstanceId::from(instance_id),
        level: 1,
        state: UnitState::Ready,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    }
}

fn recruited(events: &[GameEvent]) -> Vec<&UnitId> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::UnitRecruited { unit_id, .. } => Some(unit_id),
            _ => None,
        })
        .collect()
}

fn wounded(events: &[GameEvent]) -> Vec<&UnitId> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::UnitWounded { unit_id, .. } => Some(unit_id),
            _ => None,
        })
        .collect()
}

fn destroyed(events: &[GameEvent]) -> Vec<&UnitId> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::UnitDestroyed { unit_id, .. } => Some(unit_id),
            _ => None,
        })
        .collect()
}

/// `enemy` attacking in AssignDamage with two Peasants in play.
fn two_peasants_taking_damage(enemy: &str, first_wounded: bool, second_wounded: bool) -> GameState {
    let mut state = setup_combat_game(&[enemy]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0].units.push(peasant(FIRST_PEASANT, first_wounded));
    state.players[0].units.push(peasant(SECOND_PEASANT, second_wounded));
    state
}

fn assign_damage_to(state: &mut GameState, instance_id: &str) -> ApplyResult {
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(instance_id),
        },
        epoch,
    )
    .unwrap()
}

#[test]
fn recruiting_second_same_type_unit_emits_unit_recruited() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    super::test_sites::place_player_on_site(&mut state, SiteType::Village);
    state.players[0].units.push(peasant(FIRST_PEASANT, false));
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    state.players[0].influence_points = 20;
    state.players[0].level = 3; // two command slots
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    let mut undo = UndoStack::new();
    let res = apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS)
    });

    assert_eq!(state.players[0].units.len(), 2, "second Peasant must be recruited");
    assert_eq!(recruited(&res.events), vec![&UnitId::from(UNIT_PEASANTS)]);
    assert!(destroyed(&res.events).is_empty());
}

#[test]
fn wounding_unwounded_twin_emits_unit_wounded_when_other_copy_already_wounded() {
    let mut state = two_peasants_taking_damage(ENEMY_PROWLERS, true, false);

    let res = assign_damage_to(&mut state, SECOND_PEASANT);

    assert!(state.players[0].units[1].wounded, "targeted Peasant must be wounded");
    assert_eq!(wounded(&res.events), vec![&UnitId::from(UNIT_PEASANTS)]);
    assert!(destroyed(&res.events).is_empty());
}

#[test]
fn wounding_one_of_two_unwounded_twins_emits_single_unit_wounded() {
    let mut state = two_peasants_taking_damage(ENEMY_PROWLERS, false, false);

    let res = assign_damage_to(&mut state, SECOND_PEASANT);

    assert!(!state.players[0].units[0].wounded);
    assert!(state.players[0].units[1].wounded);
    assert_eq!(wounded(&res.events), vec![&UnitId::from(UNIT_PEASANTS)]);
}

#[test]
fn destroying_one_of_two_same_type_units_emits_unit_destroyed() {
    // Medusa's Paralyze destroys any unit it wounds.
    let mut state = two_peasants_taking_damage(ENEMY_MEDUSA, false, false);

    let res = assign_damage_to(&mut state, FIRST_PEASANT);

    assert_eq!(state.players[0].units.len(), 1, "paralyzed Peasant must be destroyed");
    assert_eq!(
        state.players[0].units[0].instance_id,
        UnitInstanceId::from(SECOND_PEASANT)
    );
    assert_eq!(destroyed(&res.events), vec![&UnitId::from(UNIT_PEASANTS)]);
    assert!(wounded(&res.events).is_empty());
    assert!(recruited(&res.events).is_empty());
}
