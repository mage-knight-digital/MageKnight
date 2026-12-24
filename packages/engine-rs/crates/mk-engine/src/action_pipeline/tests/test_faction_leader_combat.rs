//! Faction Leader combat (#530): multi-level reduction, Shield marks, per-phase
//! attack lock, and post-combat level-marker settlement.
//!
//! Dark Crusader level 5 is the workhorse: Armor 4, no resistances, not fortified.

use super::test_faction_leaders::{enter, game};
use super::*;
use crate::combat::{execute_enter_combat_entries, CombatEnemyEntry, CombatError};
use crate::combat_resolution::evaluate_attack;
use crate::legal_actions::combat::eligible_attack_targets;
use mk_data::enemies::ENEMY_PROWLERS;
use mk_types::enums::Faction::{DarkCrusaders, Elementalist};
use mk_types::ids::{CombatInstanceId, EnemyTokenId, PlayerId};

fn leader_game(faction: Faction, level: u8) -> GameState {
    let mut state = game(false, &[(faction, level)]).unwrap();
    state.round_phase = RoundPhase::PlayerTurns;
    enter(&mut state, faction, level);
    state
}

fn melee(state: &mut GameState, physical: u32) {
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.normal = physical;
    attack.normal_elements.physical = physical;
}

fn ranged(state: &mut GameState, element: fn(&mut ElementalValues) -> &mut u32, amount: u32) {
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.ranged = amount;
    *element(&mut attack.ranged_elements) = amount;
}

fn ids(raw: &[&str]) -> Vec<CombatInstanceId> {
    raw.iter().map(|id| CombatInstanceId::from(*id)).collect()
}

fn marked(state: &GameState, faction: Faction) -> Vec<u8> {
    state.faction_leaders[&faction].marked_levels.keys().copied().collect()
}

fn levels_reduced(state: &GameState, targets: &[&str], attack: CombatType) -> Option<Vec<u8>> {
    let evaluation = evaluate_attack(state, &state.players[0], &ids(targets), attack)?;
    assert_eq!(evaluation.result.success, !evaluation.leader_outcomes.is_empty());
    Some(
        evaluation
            .leader_outcomes
            .first()
            .map_or_else(Vec::new, |outcome| outcome.marked_levels.clone()),
    )
}

fn end_phase(state: &mut GameState, undo: &mut UndoStack) {
    apply_enumerated(state, undo, |a| matches!(a, LegalAction::EndCombatPhase));
}

#[test]
fn each_extra_level_costs_the_leaders_armor_again() {
    let mut state = leader_game(DarkCrusaders, 5);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    for (attack, expected) in [
        (3, None),
        (4, Some(vec![5])),
        (7, Some(vec![5])),
        (8, Some(vec![5, 4])),
        (100, Some(vec![5, 4, 3, 2, 1])),
    ] {
        melee(&mut state, attack);
        let reduced = levels_reduced(&state, &["enemy_0"], CombatType::Melee);
        match expected {
            None => assert_eq!(reduced, Some(vec![]), "attack {attack} must fail"),
            Some(levels) => assert_eq!(reduced, Some(levels), "attack {attack}"),
        }
    }
}

#[test]
fn mixed_targets_pay_the_other_armor_once() {
    let mut state = leader_game(DarkCrusaders, 5);
    // Leader (Armor 4 per level) plus Prowlers (Armor 3).
    let token = EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"));
    state.combat = None;
    execute_enter_combat_entries(
        &mut state,
        0,
        &[
            CombatEnemyEntry::faction_leader(DarkCrusaders, 5, None, true),
            CombatEnemyEntry::encounter_only(token, false),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    for (attack, expected) in [(6, vec![]), (7, vec![5]), (10, vec![5]), (11, vec![5, 4])] {
        melee(&mut state, attack);
        assert_eq!(
            levels_reduced(&state, &["enemy_0", "enemy_1"], CombatType::Melee),
            Some(expected),
            "attack {attack}"
        );
    }
}

#[test]
fn prior_marks_continue_from_the_settled_level() {
    let mut state = game(false, &[(DarkCrusaders, 5)]).unwrap();
    state.round_phase = RoundPhase::PlayerTurns;
    let owner = PlayerId::from("someone_else");
    let leader = state.faction_leaders.get_mut(&DarkCrusaders).unwrap();
    // Level 5 was marked in an earlier combat, so the marker settled on 4.
    leader.marked_levels.insert(5, owner);
    leader.current_level = 4;
    enter(&mut state, DarkCrusaders, 4);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    melee(&mut state, 8);
    assert_eq!(
        levels_reduced(&state, &["enemy_0"], CombatType::Melee),
        Some(vec![4, 3])
    );
}

#[test]
fn elusive_armor_sets_the_cost_of_each_level() {
    // Elementalist level 5: Armor 3, Elusive Armor 6 outside the Attack phase.
    let mut state = leader_game(Elementalist, 5);
    ranged(&mut state, |e| &mut e.physical, 5);
    assert_eq!(levels_reduced(&state, &["enemy_0"], CombatType::Siege), Some(vec![]));
    ranged(&mut state, |e| &mut e.physical, 12);
    assert_eq!(levels_reduced(&state, &["enemy_0"], CombatType::Siege), Some(vec![5, 4]));
}

#[test]
fn an_attack_may_not_target_two_leaders() {
    let mut state = game(false, &[(DarkCrusaders, 5), (Elementalist, 1)]).unwrap();
    state.round_phase = RoundPhase::PlayerTurns;
    execute_enter_combat_entries(
        &mut state,
        0,
        &[
            CombatEnemyEntry::faction_leader(DarkCrusaders, 5, None, true),
            CombatEnemyEntry::faction_leader(Elementalist, 1, None, true),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    melee(&mut state, 100);
    assert!(levels_reduced(&state, &["enemy_0", "enemy_1"], CombatType::Melee).is_none());
    assert!(levels_reduced(&state, &["enemy_0"], CombatType::Melee).is_some());
}

#[test]
fn combat_entry_must_use_the_dials_live_level() {
    let mut state = game(false, &[(DarkCrusaders, 5)]).unwrap();
    for stale in [4, 6] {
        let result = execute_enter_combat_entries(
            &mut state,
            0,
            &[CombatEnemyEntry::faction_leader(DarkCrusaders, stale, None, true)],
            false,
            None,
            Default::default(),
        );
        assert_eq!(
            result,
            Err(CombatError::InvalidLeaderLevel { faction: DarkCrusaders, level: stale })
        );
        assert!(state.combat.is_none());
    }
    let leader = state.faction_leaders.get_mut(&DarkCrusaders).unwrap();
    leader.defeated = true;
    leader.current_level = 0;
    assert!(execute_enter_combat_entries(
        &mut state,
        0,
        &[CombatEnemyEntry::faction_leader(DarkCrusaders, 5, None, true)],
        false,
        None,
        Default::default(),
    )
    .is_err());
}

#[test]
fn ranged_partial_reduction_keeps_the_leader_fighting_until_combat_ends() {
    let mut state = leader_game(DarkCrusaders, 5);
    let pid = state.players[0].id.clone();
    let fame = state.players[0].fame;
    let mut undo = UndoStack::new();

    // Ranged 8 against Armor 4 marks levels 5 and 4 and pays 3 Fame each.
    ranged(&mut state, |e| &mut e.physical, 8);
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    let leader = &state.faction_leaders[&DarkCrusaders];
    assert_eq!(marked(&state, DarkCrusaders), vec![4, 5]);
    assert!(leader.marked_levels.values().all(|owner| *owner == pid));
    assert_eq!((leader.current_level, leader.defeated), (5, false));
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].fame, fame + 6);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 6);

    // Same phase: the leader is locked out for this player, even with attack left over.
    ranged(&mut state, |e| &mut e.physical, 16);
    let combat = state.combat.as_ref().unwrap();
    assert!(eligible_attack_targets(combat, CombatType::Siege, &[], Some(pid.as_str())).is_empty());
    assert!(levels_reduced(&state, &["enemy_0"], CombatType::Siege).is_none());

    // Block: still a level-5 attack. Advance to the Attack phase.
    end_phase(&mut state, &mut undo);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    let view = crate::client_state::to_client_state(&state, &pid);
    assert_eq!(view.combat.unwrap().enemies[0].leader_level, Some(5));
    while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        end_phase(&mut state, &mut undo);
    }
    assert!(state.combat.as_ref().unwrap().faction_leader_attacked_in_phase.is_empty());

    // Attack phase: armor is still level 5's, and the next unmarked level is 3.
    melee(&mut state, 4);
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    assert_eq!(marked(&state, DarkCrusaders), vec![3, 4, 5]);
    assert_eq!(state.faction_leaders[&DarkCrusaders].current_level, 5);

    // The marker only moves once combat is over.
    end_phase(&mut state, &mut undo);
    assert!(state.combat.is_none());
    let leader = &state.faction_leaders[&DarkCrusaders];
    assert_eq!((leader.current_level, leader.defeated), (2, false));
    assert_eq!(marked(&state, DarkCrusaders), vec![3, 4, 5]);
    assert_eq!(state.players[0].fame, fame + 9);
}

#[test]
fn ranged_reduction_to_level_one_defeats_the_leader_once() {
    let mut state = leader_game(DarkCrusaders, 2);
    let pid = state.players[0].id.clone();
    let fame = state.players[0].fame;
    let mut undo = UndoStack::new();

    // Armor 4 and Physical-resistant: use Fire to mark levels 2 and 1.
    ranged(&mut state, |e| &mut e.fire, 8);
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_defeated);
    assert_eq!(combat.defeat_order.len(), 1);
    assert_eq!(combat.ranged_siege_defeats, 1);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
    // Per-level Fame only: no printed token Fame on top.
    assert_eq!(state.players[0].fame, fame + 6);

    end_phase(&mut state, &mut undo);
    assert!(state.combat.is_none());
    let leader = &state.faction_leaders[&DarkCrusaders];
    assert!(leader.defeated && leader.current_level == 0 && leader.position.is_none());
    assert_eq!(marked(&state, DarkCrusaders), vec![1, 2]);
    // A defeated leader still hydrates for the client.
    let view = crate::client_state::to_client_state(&state, &pid);
    assert!(view.faction_leaders[0].defeated);
}

#[test]
fn undo_restores_marks_fame_and_the_phase_lock() {
    let mut state = leader_game(DarkCrusaders, 5);
    let fame = state.players[0].fame;
    let mut undo = UndoStack::new();
    ranged(&mut state, |e| &mut e.physical, 8);
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    assert_eq!(marked(&state, DarkCrusaders), vec![4, 5]);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(marked(&state, DarkCrusaders).is_empty());
    assert_eq!(state.players[0].fame, fame);
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.fame_gained, 0);
    assert!(combat.faction_leader_attacked_in_phase.is_empty());
}

#[test]
fn other_enemies_stay_targetable_after_the_leader_is_locked() {
    let mut state = leader_game(DarkCrusaders, 5);
    let pid = state.players[0].id.clone();
    let token = EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"));
    state.combat = None;
    execute_enter_combat_entries(
        &mut state,
        0,
        &[
            CombatEnemyEntry::faction_leader(DarkCrusaders, 5, None, true),
            CombatEnemyEntry::encounter_only(token, false),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let combat = state.combat.as_mut().unwrap();
    combat.faction_leader_attacked_in_phase.insert(("enemy_0".into(), pid.clone()));
    let eligible = eligible_attack_targets(combat, CombatType::Siege, &[], Some(pid.as_str()));
    assert_eq!(eligible, ids(&["enemy_1"]));
    // Another player's lock does not apply to this one.
    combat.faction_leader_attacked_in_phase.clear();
    combat
        .faction_leader_attacked_in_phase
        .insert(("enemy_0".into(), PlayerId::from("player_9")));
    assert_eq!(
        eligible_attack_targets(combat, CombatType::Siege, &[], Some(pid.as_str())),
        ids(&["enemy_0", "enemy_1"])
    );
}

#[test]
fn combat_state_without_the_lock_loads() {
    let json = serde_json::to_value(CombatState::default()).unwrap();
    assert!(json.get("faction_leader_attacked_in_phase").is_none());
    let loaded: CombatState = serde_json::from_value(json).unwrap();
    assert!(loaded.faction_leader_attacked_in_phase.is_empty());
}

#[test]
fn level_search_never_leaves_the_marker_range() {
    let mut leader = game(false, &[(DarkCrusaders, 4)]).unwrap().faction_leaders[&DarkCrusaders].clone();
    assert_eq!(leader.next_unmarked_level(), Some(4));
    assert_eq!(leader.remaining_unmarked_levels(), vec![4, 3, 2, 1]);
    let owner = PlayerId::from("player_0");
    leader.marked_levels.insert(4, owner.clone());
    leader.marked_levels.insert(3, owner);
    assert_eq!(leader.next_unmarked_level(), Some(2));
    assert_eq!(leader.remaining_unmarked_levels(), vec![2, 1]);
}

#[test]
fn partial_reduction_is_reported_as_no_defeat() {
    for (attack, defeated, fame) in [(4, false, 3), (20, true, 15)] {
        let mut state = leader_game(DarkCrusaders, 5);
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(ids(&["enemy_0"]));
        combat.declared_attack_type = Some(CombatType::Melee);
        melee(&mut state, attack);
        let mut undo = UndoStack::new();
        let result = apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveAttack)
        });
        assert!(
            result.events.iter().any(|event| matches!(
                event,
                GameEvent::AttackResolved { defeated: d, fame_gained: f, .. }
                    if *d == defeated && *f == fame
            )),
            "attack {attack} did not report defeated={defeated}, fame={fame}"
        );
    }
}

#[test]
fn a_second_leader_cannot_be_selected_into_the_same_attack() {
    let mut state = game(false, &[(DarkCrusaders, 5), (Elementalist, 1)]).unwrap();
    state.round_phase = RoundPhase::PlayerTurns;
    execute_enter_combat_entries(
        &mut state,
        0,
        &[
            CombatEnemyEntry::faction_leader(DarkCrusaders, 5, None, true),
            CombatEnemyEntry::faction_leader(Elementalist, 1, None, true),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    melee(&mut state, 100);
    let mut undo = UndoStack::new();
    let selectable = |state: &GameState, undo: &UndoStack| {
        enumerate_legal_actions_with_undo(state, 0, undo)
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::SubsetSelect { .. }))
            .count()
    };
    assert_eq!(selectable(&state, &undo), 2);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SubsetSelect { index: 0 })
    });
    // The other leader is no longer offered, and the pick can still be confirmed and resolved.
    assert_eq!(selectable(&state, &undo), 0);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetConfirm));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::ResolveAttack));
    assert_eq!(marked(&state, DarkCrusaders).len(), 5);
    assert!(marked(&state, Elementalist).is_empty());
}

#[test]
fn defeat_effects_cannot_target_a_leader() {
    use crate::select_enemy::select_enemy_eligible_ids;
    use mk_types::pending::SelectEnemyTemplate;

    let mut state = leader_game(DarkCrusaders, 5);
    let token = EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"));
    state.combat = None;
    execute_enter_combat_entries(
        &mut state,
        0,
        &[
            CombatEnemyEntry::faction_leader(DarkCrusaders, 5, None, true),
            CombatEnemyEntry::encounter_only(token, false),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let combat = state.combat.as_ref().unwrap();
    let defeat = SelectEnemyTemplate { defeat: true, ..Default::default() };
    assert_eq!(select_enemy_eligible_ids(&state, 0, combat, &defeat), vec!["enemy_1".to_string()]);
    // Effects that only weaken the leader still reach it.
    let weaken = SelectEnemyTemplate { armor_change: -1, ..Default::default() };
    assert_eq!(select_enemy_eligible_ids(&state, 0, combat, &weaken).len(), 2);
}

#[test]
fn client_previews_the_levels_a_declared_attack_would_mark() {
    let mut state = leader_game(DarkCrusaders, 5);
    let pid = state.players[0].id.clone();
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.declared_attack_targets = Some(ids(&["enemy_0"]));
    combat.declared_attack_type = Some(CombatType::Melee);
    for (attack, expected) in [(8, Some(2)), (4, Some(1)), (3, None)] {
        melee(&mut state, attack);
        let view = crate::client_state::to_client_state(&state, &pid).combat.unwrap();
        assert_eq!(view.declared_attack_levels_reduced, expected, "attack {attack}");
    }
}

// ---- Faction Leader summons (#1559) ----

fn summoned(state: &GameState) -> Vec<(EnemyColor, Option<Faction>)> {
    state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .filter(|e| e.is_summoned())
        .map(|e| {
            let def = mk_data::enemies::get_enemy(e.enemy_id.as_str()).unwrap();
            (def.color, def.faction)
        })
        .collect()
}

#[test]
fn summon_only_dark_crusader_levels_summon_each_listed_entry() {
    for (level, color) in [
        (4, EnemyColor::Green),
        (7, EnemyColor::Brown),
        (10, EnemyColor::Red),
    ] {
        let mut state = leader_game(DarkCrusaders, level);
        let mut undo = UndoStack::new();
        end_phase(&mut state, &mut undo);
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
        let drawn = summoned(&state);
        // The dial lists two summons of the level's color.
        assert_eq!(drawn.len(), 2, "level {level}");
        assert!(
            drawn.iter().all(|d| *d == (color, Some(DarkCrusaders))),
            "level {level}: {drawn:?}"
        );
        let combat = state.combat.as_ref().unwrap();
        assert!(combat.enemies[0].is_summoner_hidden, "level {level}");
        assert!(combat.enemies[0].is_faction_leader());
    }
}

#[test]
fn leader_levels_with_printed_attacks_summon_nothing() {
    let mut state = leader_game(DarkCrusaders, 5);
    let mut undo = UndoStack::new();
    end_phase(&mut state, &mut undo);
    assert!(summoned(&state).is_empty());
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
}

#[test]
fn leader_summons_are_deterministic_for_a_seed() {
    let run = || {
        let mut state = leader_game(DarkCrusaders, 7);
        let mut undo = UndoStack::new();
        end_phase(&mut state, &mut undo);
        state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .map(|e| e.instance_id.as_str().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}
