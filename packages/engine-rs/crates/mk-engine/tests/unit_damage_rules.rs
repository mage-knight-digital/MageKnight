//! Rulebook regression tests for Assign Damage Phase (steps 3–6, #1398):
//! - Non-resistant units are wounded on any assigned damage > 0 and carry over excess
//! - Resistant units absorb up to Armor without a Wound, then Armor again with a Wound (2×Armor total)
//! - Non-wounding absorption (resistance or Banner of Fortitude) locks the unit out for the combat
//! - Banner of Fortitude negates the wound/Poison/Paralyze but still carries over excess damage
//! - EndCombatPhase is hidden and rejected while unassigned or partial damage remains

use mk_data::cards::{CARD_BANNER_OF_FORTITUDE, CARD_WOUND};
use mk_data::enemies::{
    ENEMY_CURSED_HAGS, ENEMY_DIGGERS, ENEMY_FREEZERS, ENEMY_GARGOYLE, ENEMY_IRONCLADS,
    ENEMY_MEDUSA, ENEMY_MUMMY, ENEMY_PROWLERS, ENEMY_WEREWOLF,
};
use mk_data::units::{UNIT_DELPHANA_MASTERS, UNIT_GUARDIAN_GOLEMS, UNIT_PEASANTS};
use mk_engine::{
    action_pipeline::apply_legal_action,
    combat::execute_enter_combat,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game,
    undo::UndoStack,
};
use mk_types::{
    enums::{CombatPhase, Hero, RoundPhase, TimeOfDay, UnitState},
    events::GameEvent,
    ids::{CardId, EnemyTokenId, ModifierId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    modifier::{
        ActiveModifier, EnemyStat, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    },
    state::{BannerAttachment, GameState, PlayerUnit},
};

const UNIT_0: &str = "unit_0";
const UNIT_1: &str = "unit_1";
const ENEMY_0: &str = "enemy_0";
const MOD_ATK_PLUS_1: &str = "test_atk_plus_1";

fn setup_assign_damage_combat(enemy_ids: &[&str]) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].armor = 2;

    let tokens: Vec<EnemyTokenId> = enemy_ids
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format!("{id}_{}", i + 1)))
        .collect();
    execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default()).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    (state, UndoStack::new())
}

fn push_unit(state: &mut GameState, instance_id: &str, unit_id: &str) {
    let level = mk_data::units::get_unit(unit_id).unwrap().level;
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

fn hand_wounds(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn apply_action(
    state: &mut GameState,
    undo: &mut UndoStack,
    action: &LegalAction,
) -> Result<Vec<GameEvent>, mk_engine::action_pipeline::ApplyError> {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, action, epoch).map(|r| r.events)
}

#[test]
fn non_resistant_unit_wounds_on_any_damage_within_armor() {
    // Diggers: 3 Physical. Peasants: Armor 3, no resistances.
    // Rulebook: non-resistant unit is wounded on any damage > 0, absorbing up to Armor (0 left).
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_DIGGERS]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);

    let events = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        },
    )
    .unwrap();

    assert!(
        state.players[0].units[0].wounded,
        "Non-resistant Peasants (Armor 3) must be wounded by 3 Physical damage"
    );
    assert!(
        state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "3 damage absorbed by Armor 3 leaves 0 remaining"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 3,
            wounds: 1,
            target_unit_id: Some(uid),
            ..
        } if uid.as_str() == UNIT_PEASANTS
    )));
}

#[test]
fn unit_to_unit_to_hero_split_with_undo_and_phase_guard() {
    // Ironclads: 4 Physical Brutal => 8 effective damage.
    // Unit 1 (Peasants, Armor 3): wounded, 3 absorbed, 5 left.
    // Unit 2 (Peasants, Armor 3): wounded, 3 absorbed, 2 left.
    // EndCombatPhase hidden & directly rejected while 2 remains.
    // Undo restores 5 left & Unit 2 unwounded.
    // Assign remaining 5 to Hero (Armor 2): ceil(5/2) = 3 wounds, EndCombatPhase now legal.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_IRONCLADS]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    push_unit(&mut state, UNIT_1, UNIT_PEASANTS);

    // Step 1: Unit 1 absorbs 3 -> 5 remaining.
    let events_u1 = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        },
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "5 damage must remain unassigned after Unit 1 absorbs 3 of 8"
    );
    assert!(events_u1.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 3,
            wounds: 1,
            ..
        }
    )));

    // Step 2: Unit 2 absorbs 3 -> 2 remaining.
    let events_u2 = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_1),
        },
    )
    .unwrap();
    assert!(state.players[0].units[1].wounded);
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "2 damage must remain unassigned after Unit 2 absorbs 3 of 5"
    );
    assert!(events_u2.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 3,
            wounds: 1,
            ..
        }
    )));

    // EndCombatPhase must be hidden AND directly rejected.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::EndCombatPhase),
        "EndCombatPhase must not be enumerated while 2 carryover damage remains"
    );
    assert!(
        apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase).is_err(),
        "EndCombatPhase must be directly rejected while 2 carryover damage remains"
    );

    // Undo restores Unit 2 unwounded and 5 damage remaining (3 absorbed by Unit 1).
    apply_action(&mut state, &mut undo, &LegalAction::Undo).unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(!state.players[0].units[1].wounded);
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // Assign remaining 5 to Hero (Armor 2) -> ceil(5/2) = 3 hand wounds.
    let wounds_before = hand_wounds(&state);
    let events_hero = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
    )
    .unwrap();
    assert_eq!(
        hand_wounds(&state) - wounds_before,
        3,
        "Remaining 5 damage on Hero Armor 2 must deal 3 wounds"
    );
    assert!(events_hero.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 5,
            wounds: 3,
            target_unit_id: None,
            ..
        }
    )));
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    assert!(state.combat.as_ref().unwrap().enemies[0].damage_assigned);

    // EndCombatPhase is now legal and advances to Attack phase.
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_after.actions.contains(&LegalAction::EndCombatPhase));
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
}

#[test]
fn resistant_unit_two_times_armor_and_combat_lockout() {
    // Part A: 7 Physical (Werewolf) on Guardian Golems (Armor 3, Physical resist):
    // First 3 resisted without wound, next 3 absorbed with wound, 1 carries over (2×3 = 6 absorbed).
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_WEREWOLF]);
    push_unit(&mut state, UNIT_0, UNIT_GUARDIAN_GOLEMS);

    let events = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        },
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(state.players[0].units[0].used_resistance_this_combat);
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "1 damage must carry over after Guardian Golems absorbs 6 of 7"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 6,
            wounds: 1,
            ..
        }
    )));

    // Hero (Armor 2) takes remaining 1 damage -> 1 wound.
    let wounds_before = hand_wounds(&state);
    let hero_events = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
    )
    .unwrap();
    assert_eq!(hand_wounds(&state) - wounds_before, 1);
    assert!(hero_events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 1,
            wounds: 1,
            target_unit_id: None,
            ..
        }
    )));

    // Part B: 3 Physical (Diggers) on Guardian Golems (Armor 3, Physical resist):
    // 0 wounds, 0 left, locked out from enemy 1 in same combat, resets after end_combat.
    let (mut state2, mut undo2) = setup_assign_damage_combat(&[ENEMY_DIGGERS, ENEMY_DIGGERS]);
    push_unit(&mut state2, UNIT_0, UNIT_GUARDIAN_GOLEMS);

    apply_action(
        &mut state2,
        &mut undo2,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        },
    )
    .unwrap();
    assert!(!state2.players[0].units[0].wounded);
    assert!(state2.players[0].units[0].used_resistance_this_combat);
    assert!(state2.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // Excluded from legal actions AND directly rejected for enemy 1 in same combat.
    let legal = enumerate_legal_actions_with_undo(&state2, 0, &undo2);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "Resistant unit that absorbed non-wounding damage must be locked out this combat"
    );
    assert!(
        apply_action(
            &mut state2,
            &mut undo2,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 1,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
        )
        .is_err(),
        "Direct AssignDamageToUnit must reject locked-out resistant unit"
    );

    // Finish combat -> lockout resets in the next combat.
    apply_action(
        &mut state2,
        &mut undo2,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
    )
    .unwrap();
    apply_action(&mut state2, &mut undo2, &LegalAction::EndCombatPhase).unwrap();
    apply_action(&mut state2, &mut undo2, &LegalAction::EndCombatPhase).unwrap();
    assert!(state2.combat.is_none());
    assert!(!state2.players[0].units[0].used_resistance_this_combat);

    // Next combat: Guardian Golems is eligible again.
    let token = EnemyTokenId::from(format!("{ENEMY_DIGGERS}_3"));
    execute_enter_combat(&mut state2, 0, &[token], false, None, Default::default()).unwrap();
    state2.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let next_legal = enumerate_legal_actions_with_undo(&state2, 0, &undo2);
    assert!(next_legal.actions.contains(&LegalAction::AssignDamageToUnit {
        enemy_index: 0,
        attack_index: 0,
        unit_instance_id: UnitInstanceId::from(UNIT_0),
    }));
}

#[test]
fn banner_of_fortitude_carries_over_and_locks_out_unit_for_combat() {
    // Peasants (Armor 3) + Banner of Fortitude vs Gargoyle (5 Physical) and Prowlers (4 Physical).
    // Absorbing Gargoyle: 0 wounds, Fortitude flips, 2 damage carries over, Peasants locked out
    // for the remaining 2 AND for Prowlers in the same combat.
    // In a second combat in the same round, spent Fortitude does not prevent a wound.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_GARGOYLE, ENEMY_PROWLERS]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: UnitInstanceId::from(UNIT_0),
        is_used_this_round: false,
    });

    let events = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        },
    )
    .unwrap();
    assert!(!state.players[0].units[0].wounded);
    assert!(state.players[0].attached_banners[0].is_used_this_round);
    assert!(state.players[0].units[0].used_resistance_this_combat);
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "2 damage must carry over after Fortitude-protected Peasants absorbs 3 of 5"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 3,
            wounds: 0,
            ..
        }
    )));

    // Peasants cannot absorb the remaining 2 damage OR Prowlers' attack in the same combat.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "Fortitude-protected unit cannot be assigned damage again this combat"
    );
    assert!(
        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
        )
        .is_err()
    );
    assert!(
        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 1,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
        )
        .is_err()
    );

    // Hero takes remaining 2 from Gargoyle (1 wound) + 4 from Prowlers (2 wounds).
    let wounds_before = hand_wounds(&state);
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
    )
    .unwrap();
    assert_eq!(hand_wounds(&state) - wounds_before, 1);

    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
    )
    .unwrap();
    assert_eq!(hand_wounds(&state) - wounds_before, 3);

    // End combat -> combat lockout clears, but Fortitude remains spent for the round.
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase).unwrap();
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase).unwrap();
    assert!(state.combat.is_none());
    assert!(!state.players[0].units[0].used_resistance_this_combat);
    assert!(state.players[0].attached_banners[0].is_used_this_round);

    // Second combat in the same round: Peasants is eligible, spent Fortitude cannot prevent wound.
    let token = EnemyTokenId::from(format!("{ENEMY_DIGGERS}_3"));
    execute_enter_combat(&mut state, 0, &[token], false, None, Default::default()).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        },
    )
    .unwrap();
    assert!(
        state.players[0].units[0].wounded,
        "Spent Banner of Fortitude must not prevent a wound in a second combat this round"
    );
}

#[test]
fn poison_and_paralyze_around_resistance_threshold() {
    // 1. Resistant Armor 3 unit taking 3 Poison (Cursed Hags) -> 0 wounds, survives, locked out.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_CURSED_HAGS]);
        push_unit(&mut state, UNIT_0, UNIT_GUARDIAN_GOLEMS);
        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
        )
        .unwrap();
        assert_eq!(state.players[0].units.len(), 1);
        assert!(!state.players[0].units[0].wounded);
        assert!(!state.players[0].units[0].poisoned);
        assert!(state.players[0].units[0].used_resistance_this_combat);
        assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    }

    // 2. Resistant Armor 3 unit taking 3 Ice Paralyze (Freezers on Delphana Masters) -> 0 wounds, survives, locked out.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_FREEZERS]);
        push_unit(&mut state, UNIT_0, UNIT_DELPHANA_MASTERS);
        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
        )
        .unwrap();
        assert_eq!(state.players[0].units.len(), 1);
        assert!(!state.players[0].units[0].wounded);
        assert!(state.players[0].units[0].used_resistance_this_combat);
        assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    }

    // 3. Resistant Armor 3 unit taking 4 Poison (Mummy) -> 2 Wounds (not destroyed), 0 left.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_MUMMY]);
        push_unit(&mut state, UNIT_0, UNIT_GUARDIAN_GOLEMS);
        let events = apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
        )
        .unwrap();
        assert_eq!(state.players[0].units.len(), 1);
        assert!(state.players[0].units[0].wounded);
        assert!(state.players[0].units[0].poisoned);
        assert_eq!(state.players[0].units[0].wound_count(), 2);
        assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::DamageAssigned {
                damage: 4,
                wounds: 2,
                poison: true,
                unit_destroyed: false,
                ..
            }
        )));
    }

    // 4. Resistant Armor 3 unit taking 7 Paralyze (Medusa 6 + Attack +1) -> destroyed and 1 carries over.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_MEDUSA]);
        push_unit(&mut state, UNIT_0, UNIT_GUARDIAN_GOLEMS);
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_ATK_PLUS_1),
            source: ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from(MOD_ATK_PLUS_1),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: ENEMY_0.to_string(),
            },
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Attack,
                amount: 1,
                minimum: 0,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let events = apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
        )
        .unwrap();
        assert!(state.players[0].units.is_empty(), "7 Paralyze must destroy Guardian Golems");
        assert!(
            !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
            "1 damage must carry over after Guardian Golems absorbs 6 of 7 Paralyze"
        );
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::DamageAssigned {
                damage: 6,
                wounds: 1,
                unit_destroyed: true,
                paralyze: true,
                ..
            }
        )));

        // Hero takes the remaining 1 Paralyze damage -> 1 wound + paralyze flag set.
        let wounds_before = hand_wounds(&state);
        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
        )
        .unwrap();
        assert_eq!(hand_wounds(&state) - wounds_before, 1);
        assert!(state.combat.as_ref().unwrap().has_paralyze_damage_to_hero);
    }
}

#[test]
fn early_end_combat_phase_rejected_with_unassigned_damage() {
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_PROWLERS]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::EndCombatPhase));
    assert!(
        apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase).is_err(),
        "EndCombatPhase must be rejected when enemy damage has not been assigned"
    );
}
