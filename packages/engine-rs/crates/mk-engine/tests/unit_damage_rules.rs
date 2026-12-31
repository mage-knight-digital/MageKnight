//! Rulebook regression tests for Assign Damage Phase (steps 3–6, #1398):
//! - Non-resistant units are wounded on any assigned damage > 0 and carry over excess
//! - Resistant units absorb up to Armor without a Wound, then Armor again with a Wound (2×Armor total)
//! - Non-wounding absorption (resistance or Banner of Fortitude) locks the unit out for the combat
//! - Banner of Fortitude negates the wound/Poison/Paralyze but still carries over excess damage
//! - EndCombatPhase is hidden and rejected while unassigned or partial damage remains

use mk_data::cards::{
    CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_PROTECTION, CARD_FORCE_OF_NATURE, CARD_MARCH,
    CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_AIR_ELEMENTAL, ENEMY_CORRUPTED_PRIESTS, ENEMY_CURSED_HAGS, ENEMY_DIGGERS,
    ENEMY_FIRE_MAGES, ENEMY_FREEZERS, ENEMY_GARGOYLE, ENEMY_GIBBERING_GHOULS, ENEMY_HIGH_DRAGON,
    ENEMY_HYDRA, ENEMY_IRONCLADS, ENEMY_LIGHTNING_DRAGON, ENEMY_MEDUSA, ENEMY_MUMMY,
    ENEMY_ORC_TRACKER, ENEMY_PROWLERS, ENEMY_STORM_DRAGON, ENEMY_VAMPIRE, ENEMY_WEREWOLF,
};
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_DELPHANA_MASTERS, UNIT_FIRE_GOLEMS, UNIT_FIRE_MAGES,
    UNIT_GUARDIAN_GOLEMS, UNIT_ICE_MAGES, UNIT_PEASANTS, UNIT_SHOCKTROOPS, UNIT_SORCERERS,
};
use mk_engine::{
    action_pipeline::apply_legal_action,
    combat::execute_enter_combat,
    cooperative_assault::active_cooperative_participant_idx,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_two_player_game},
    undo::UndoStack,
};
use mk_types::{
    enums::{CombatContext, CombatPhase, Element, Hero, ResistanceElement, RoundPhase, TimeOfDay, UnitState},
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
const ENEMY_1: &str = "enemy_1";
const MOD_ATK_PLUS_1: &str = "test_atk_plus_1";
const MOD_ATK_PLUS_4: &str = "test_atk_plus_4";
const MOD_GRANT_ICE: &str = "test_grant_ice";
const MOD_HERO_REDUCE: &str = "test_hero_reduce_2";
const TAUNT_ABILITY_IDX: usize = 2;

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

#[test]
fn banner_of_fortitude_preserves_banner_on_full_resist_and_negates_paralyze_with_carryover() {
    // 1. Guardian Golems (Armor 3, Physical resist) + Fortitude taking 3 Physical (Diggers):
    // fully resisted -> 0 wounds, banner stays unflipped, unit still locked out for combat.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_DIGGERS]);
        push_unit(&mut state, UNIT_0, UNIT_GUARDIAN_GOLEMS);
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: UnitInstanceId::from(UNIT_0),
            is_used_this_round: false,
        });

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
        assert!(!state.players[0].units[0].wounded);
        assert!(
            !state.players[0].attached_banners[0].is_used_this_round,
            "Fortitude must not flip when damage is fully absorbed by resistance"
        );
        assert!(state.players[0].units[0].used_resistance_this_combat);
    }

    // 2. Peasants (Armor 3) + Fortitude taking 6 Paralyze (Medusa):
    // survives unwounded, Fortitude flips, 3 absorbed, 3 carries over, unit locked out.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_MEDUSA]);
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
        assert_eq!(state.players[0].units.len(), 1);
        assert!(!state.players[0].units[0].wounded);
        assert!(state.players[0].attached_banners[0].is_used_this_round);
        assert!(state.players[0].units[0].used_resistance_this_combat);
        assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::DamageAssigned {
                damage: 3,
                wounds: 0,
                unit_destroyed: false,
                paralyze: false,
                ..
            }
        )));
    }
}

#[test]
fn cold_fire_dual_resistance_matrix() {
    // Dual Fire+Ice printed units resist Cold Fire (0 wounds up to Armor, 2×Armor total):
    // - Altem Mages (Armor 5): 4 ColdFire -> 0 wounds, 0 left; 12 ColdFire (High Dragon Brutal) -> wounded, 10 absorbed, 2 left.
    // - Sorcerers (Armor 4): 4 ColdFire -> 0 wounds, 0 left; 6 ColdFire (Lightning Dragon) -> wounded, 6 absorbed, 0 left.
    // - Delphana Masters (Armor 3): 3 ColdFire (Air Elemental) -> 0 wounds, 0 left; 6 ColdFire -> wounded, 6 absorbed, 0 left.
    // Single-element units do NOT resist Cold Fire:
    // - Fire Mages (Armor 4, Fire only): 4 ColdFire -> wounded, 4 absorbed; 6 ColdFire -> wounded, 4 absorbed, 2 left.
    // - Ice Mages (Armor 4, Ice only): 4 ColdFire -> wounded, 4 absorbed; 6 ColdFire -> wounded, 4 absorbed, 2 left.
    // Fire Mages + granted Ice resistance DOES resist Cold Fire (0 wounds up to 4, 2×4 = 8 total):
    // - 4 ColdFire -> 0 wounds, 4 absorbed, 0 left; 6 ColdFire -> wounded, 6 absorbed, 0 left;
    // - 12 ColdFire (High Dragon Brutal) -> wounded, 8 absorbed, 4 left.

    struct ColdFireCase {
        unit_id: &'static str,
        enemy_id: &'static str,
        granted: Option<ResistanceElement>,
        expect_wounded: bool,
        expect_absorbed: u32,
        expect_complete: bool,
    }

    let cases = [
        ColdFireCase { unit_id: UNIT_ALTEM_MAGES, enemy_id: ENEMY_CORRUPTED_PRIESTS, granted: None, expect_wounded: false, expect_absorbed: 4, expect_complete: true },
        ColdFireCase { unit_id: UNIT_ALTEM_MAGES, enemy_id: ENEMY_HIGH_DRAGON, granted: None, expect_wounded: true, expect_absorbed: 10, expect_complete: false },
        ColdFireCase { unit_id: UNIT_SORCERERS, enemy_id: ENEMY_CORRUPTED_PRIESTS, granted: None, expect_wounded: false, expect_absorbed: 4, expect_complete: true },
        ColdFireCase { unit_id: UNIT_SORCERERS, enemy_id: ENEMY_LIGHTNING_DRAGON, granted: None, expect_wounded: true, expect_absorbed: 6, expect_complete: true },
        ColdFireCase { unit_id: UNIT_DELPHANA_MASTERS, enemy_id: ENEMY_AIR_ELEMENTAL, granted: None, expect_wounded: false, expect_absorbed: 3, expect_complete: true },
        ColdFireCase { unit_id: UNIT_DELPHANA_MASTERS, enemy_id: ENEMY_LIGHTNING_DRAGON, granted: None, expect_wounded: true, expect_absorbed: 6, expect_complete: true },
        ColdFireCase { unit_id: UNIT_FIRE_MAGES, enemy_id: ENEMY_CORRUPTED_PRIESTS, granted: None, expect_wounded: true, expect_absorbed: 4, expect_complete: true },
        ColdFireCase { unit_id: UNIT_FIRE_MAGES, enemy_id: ENEMY_LIGHTNING_DRAGON, granted: None, expect_wounded: true, expect_absorbed: 4, expect_complete: false },
        ColdFireCase { unit_id: UNIT_ICE_MAGES, enemy_id: ENEMY_CORRUPTED_PRIESTS, granted: None, expect_wounded: true, expect_absorbed: 4, expect_complete: true },
        ColdFireCase { unit_id: UNIT_ICE_MAGES, enemy_id: ENEMY_LIGHTNING_DRAGON, granted: None, expect_wounded: true, expect_absorbed: 4, expect_complete: false },
        ColdFireCase { unit_id: UNIT_FIRE_MAGES, enemy_id: ENEMY_CORRUPTED_PRIESTS, granted: Some(ResistanceElement::Ice), expect_wounded: false, expect_absorbed: 4, expect_complete: true },
        ColdFireCase { unit_id: UNIT_FIRE_MAGES, enemy_id: ENEMY_LIGHTNING_DRAGON, granted: Some(ResistanceElement::Ice), expect_wounded: true, expect_absorbed: 6, expect_complete: true },
        ColdFireCase { unit_id: UNIT_FIRE_MAGES, enemy_id: ENEMY_HIGH_DRAGON, granted: Some(ResistanceElement::Ice), expect_wounded: true, expect_absorbed: 8, expect_complete: false },
    ];

    for ColdFireCase {
        unit_id,
        enemy_id,
        granted,
        expect_wounded,
        expect_absorbed,
        expect_complete,
    } in cases
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[enemy_id]);
        push_unit(&mut state, UNIT_0, unit_id);
        if let Some(res_elem) = granted {
            let pid = state.players[0].id.clone();
            state.active_modifiers.push(ActiveModifier {
                id: ModifierId::from(MOD_GRANT_ICE),
                source: ModifierSource::Card {
                    card_id: CardId::from(CARD_FORCE_OF_NATURE),
                    player_id: pid.clone(),
                },
                duration: ModifierDuration::Combat,
                scope: ModifierScope::OneUnit { unit_index: 0 },
                effect: ModifierEffect::GrantResistances {
                    resistances: vec![res_elem],
                },
                created_at_round: 1,
                created_by_player_id: pid,
            });
        }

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

        assert_eq!(
            state.players[0].units[0].wounded, expect_wounded,
            "wounded mismatch for {unit_id} vs {enemy_id} (granted={granted:?})"
        );
        assert_eq!(
            state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
            expect_complete,
            "completion mismatch for {unit_id} vs {enemy_id} (granted={granted:?})"
        );
        assert!(
            events.iter().any(|e| matches!(
                e,
                GameEvent::DamageAssigned { damage, .. } if *damage == expect_absorbed
            )),
            "expected absorbed={expect_absorbed} for {unit_id} vs {enemy_id} (granted={granted:?}), got {events:?}"
        );
    }
}

#[test]
fn shocktroops_taunt_assassination_carryover() {
    // Orc Tracker: 4 Physical, Assassination. Add +4 Attack modifier -> 8 Physical.
    // Activate Shocktroops Taunt (-3 Attack + redirect) -> 5 effective Physical Assassination.
    // Shocktroops (Armor 3) MUST take damage first -> wounded, absorbs 3, leaves 2.
    // Remaining 2 CANNOT go to unwounded Peasants (Assassination still applies) and must go to Hero.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_ORC_TRACKER]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_unit(&mut state, UNIT_0, UNIT_SHOCKTROOPS);
    push_unit(&mut state, UNIT_1, UNIT_PEASANTS);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_ATK_PLUS_4),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: ENEMY_0.to_string(),
        },
        effect: ModifierEffect::EnemyStat {
            stat: EnemyStat::Attack,
            amount: 4,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // Activate Shocktroops Taunt in Block phase (single enemy auto-targets enemy_0).
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_0),
            ability_index: TAUNT_ABILITY_IDX,
        },
    )
    .unwrap();
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);

    // Step 1: ONLY Shocktroops is legal (Hero and Peasants excluded).
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal
            .actions
            .iter()
            .filter(|a| !matches!(a, LegalAction::Undo))
            .collect::<Vec<_>>(),
        vec![&LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        }]
    );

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
    assert!(state.players[0].units[0].wounded);
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // Step 2: 2 carryover remains. Assassination still blocks Peasants (both enumerated & direct).
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_after
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "Unwounded Peasants must NOT be offered for Assassination carryover"
    );
    assert!(
        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_1),
            },
        )
        .is_err(),
        "Direct assignment of Assassination carryover to Peasants must be rejected"
    );
    assert!(legal_after.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 0,
        attack_index: 0,
    }));

    // Hero (Armor 2) takes remaining 2 damage -> 1 wound.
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
            damage: 2,
            wounds: 1,
            target_unit_id: None,
            ..
        }
    )));
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
}

#[test]
fn vampiric_across_split_assignment() {
    // 1. Vampire (5 Physical Vampiric) -> Peasants (Armor 3, wounded, +1) + Hero (Armor 2, 2 left => 1 wound, +1) = +2.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_VAMPIRE]);
        push_unit(&mut state, UNIT_0, UNIT_PEASANTS);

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
        assert_eq!(
            state.combat.as_ref().unwrap().vampiric_armor_bonus.get(ENEMY_0).copied(),
            Some(1),
            "Wounding Peasants must add +1 Vampiric armor"
        );

        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
        )
        .unwrap();
        assert_eq!(
            state.combat.as_ref().unwrap().vampiric_armor_bonus.get(ENEMY_0).copied(),
            Some(2),
            "Hero taking 1 carryover wound must add +1 more Vampiric armor (+2 total)"
        );
    }

    // 2. Fully resisted unit (Fire Golems, Armor 4, Physical resist vs Gibbering Ghouls 4 Physical Vampiric) -> +0.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_GIBBERING_GHOULS]);
        push_unit(&mut state, UNIT_0, UNIT_FIRE_GOLEMS);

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
        assert!(!state.players[0].units[0].wounded);
        assert_eq!(
            state.combat.as_ref().unwrap().vampiric_armor_bonus.get(ENEMY_0).copied(),
            None,
            "Fully resisted Vampiric damage must add +0 armor"
        );
    }

    // 3. Fortitude-negated unit (Peasants Armor 3 + Fortitude vs Vampire 5 Physical Vampiric):
    // Unit absorbs 3 with 0 wounds (+0 Vampiric), Hero takes remaining 2 (+1 Vampiric) -> +1 total.
    {
        let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_VAMPIRE]);
        push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: UnitInstanceId::from(UNIT_0),
            is_used_this_round: false,
        });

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
        assert_eq!(
            state.combat.as_ref().unwrap().vampiric_armor_bonus.get(ENEMY_0).copied(),
            None,
            "Fortitude-negated unit must add +0 Vampiric armor"
        );

        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
        )
        .unwrap();
        assert_eq!(
            state.combat.as_ref().unwrap().vampiric_armor_bonus.get(ENEMY_0).copied(),
            Some(1),
            "Only the Hero's carryover wound should add +1 Vampiric armor"
        );
    }
}

#[test]
fn hero_damage_reduction_after_unit_carryover() {
    // Gargoyle: 5 Physical. Peasants (Armor 3) absorbs 3 -> leaves 2.
    // HeroDamageReduction(2, Physical) reduces leftover 2 -> 0 (0 hero wounds, modifier consumed).
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_GARGOYLE]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_HERO_REDUCE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::HeroDamageReduction {
            amount: 2,
            elements: vec![Element::Physical],
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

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
    assert!(state.players[0].units[0].wounded);
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    assert!(
        state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_HERO_REDUCE),
        "HeroDamageReduction must not be consumed during unit assignment"
    );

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
    assert_eq!(hand_wounds(&state), wounds_before, "Leftover 2 reduced to 0 deals 0 hero wounds");
    assert!(
        !state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_HERO_REDUCE),
        "HeroDamageReduction must be consumed when applied to carryover"
    );
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    assert!(hero_events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            damage: 0,
            wounds: 0,
            target_unit_id: None,
            ..
        }
    )));
}

#[test]
fn cooperative_assault_split_damage_keeps_assignee_and_blocks_proposer() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].armor = 2;
    state.players[1].armor = 2;

    // Give invitee (player 1) Peasants (Armor 3) to partially absorb Gargoyle (5 Physical).
    state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_0),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let tokens = [
        EnemyTokenId::from(format!("{ENEMY_DIGGERS}_1")),
        EnemyTokenId::from(format!("{ENEMY_GARGOYLE}_2")),
    ];
    execute_enter_combat(&mut state, 0, &tokens, true, None, Default::default()).unwrap();
    {
        let combat = state.combat.as_mut().unwrap();
        let mut assignments = std::collections::BTreeMap::new();
        assignments.insert(state.players[0].id.as_str().to_string(), vec![ENEMY_0.to_string()]);
        assignments.insert(state.players[1].id.as_str().to_string(), vec![ENEMY_1.to_string()]);
        combat.enemy_assignments = Some(assignments);
        combat.cooperative_participants = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        combat.active_cooperative_participant_idx = Some(1);
        combat.combat_context = CombatContext::CooperativeAssault;
        combat.phase = CombatPhase::AssignDamage;
        // Proposer's enemy_0 is already blocked and invitee (player 1) is the active fighter.
        combat.enemies[0].attacks_blocked[0] = true;
        combat.enemies[0].is_blocked = true;
    }

    let mut undo = UndoStack::new();
    assert_eq!(active_cooperative_participant_idx(&state), Some(1));

    // Invitee assigns partial damage (3 of 5) to their Peasants -> 2 carryover remains.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_0),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[1].units[0].wounded);
    assert_eq!(
        active_cooperative_participant_idx(&state),
        Some(1),
        "active cooperative participant must stay on invitee while 2 carryover damage remains"
    );

    // Proposer has no legal actions while invitee is the active cooperative fighter.
    let p0_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(p0_legal.actions.is_empty());
    // Invitee cannot end AssignDamage while 2 carryover damage remains.
    let p1_legal_mid = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(!p1_legal_mid.actions.contains(&LegalAction::EndCombatPhase));

    // Invitee finishes assigning the remaining 2 damage to their Hero -> 1 wound.
    let p1_wounds_before = state.players[1]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let p1_wounds_after = state.players[1]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(p1_wounds_after - p1_wounds_before, 1);

    // Now invitee's EndCombatPhase is legal and advances to Attack.
    let p1_legal_after = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(p1_legal_after.actions.contains(&LegalAction::EndCombatPhase));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
}

#[test]
fn multi_attack_enemy_damage_assigned_tracks_all_unprevented_attacks() {
    // Hydra has 3 attacks of 2 Physical each. Mark attack 2 blocked.
    // Assigning attack 0 must leave enemy.damage_assigned == false until attack 1 is also assigned.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_HYDRA]);
    state.combat.as_mut().unwrap().enemies[0].attacks_blocked[2] = true;

    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
    )
    .unwrap();
    let enemy = &state.combat.as_ref().unwrap().enemies[0];
    assert!(enemy.attacks_damage_assigned[0]);
    assert!(!enemy.attacks_damage_assigned[1]);
    assert!(
        !enemy.damage_assigned,
        "enemy.damage_assigned must remain false while attack 1 is unassigned"
    );

    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 1,
        },
    )
    .unwrap();
    let enemy = &state.combat.as_ref().unwrap().enemies[0];
    assert!(enemy.attacks_damage_assigned[1]);
    assert!(
        enemy.damage_assigned,
        "enemy.damage_assigned must become true once all unblocked attacks are assigned"
    );
}

#[test]
fn banner_of_protection_basic_pve_damage_and_resistance() {
    // Peasants (Armor 3, no printed resistances) with Banner of Protection:
    // effective Armor 4, resists Fire, Ice, and ColdFire (absorbing 4 damage unwounded
    // and setting used_resistance_this_combat), while 4 Physical wounds normally.
    let attach_protection = |state: &mut GameState| {
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_PROTECTION),
            unit_instance_id: UnitInstanceId::from(UNIT_0),
            is_used_this_round: false,
        });
    };

    // Fire 4 (Fire Mages 6 Fire - 2 Attack modifier): absorbed unwounded (Armor 3 + 1).
    const MOD_ATK_MINUS_2: &str = "test_atk_minus_2";
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_FIRE_MAGES]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    attach_protection(&mut state);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_ATK_MINUS_2),
        source: ModifierSource::Skill {
            skill_id: mk_types::ids::SkillId::from(MOD_ATK_MINUS_2),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: ENEMY_0.to_string(),
        },
        effect: ModifierEffect::EnemyStat {
            stat: EnemyStat::Attack,
            amount: -2,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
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
        !state.players[0].units[0].wounded,
        "4 Fire must not wound Peasants with Banner of Protection (effective Armor 4)"
    );
    assert!(state.players[0].units[0].used_resistance_this_combat);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // Ice 4 (Storm Dragon): absorbed unwounded.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_STORM_DRAGON]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    attach_protection(&mut state);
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
    assert!(!state.players[0].units[0].wounded, "4 Ice must not wound Peasants with Banner of Protection");
    assert!(state.players[0].units[0].used_resistance_this_combat);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // ColdFire 4 (Corrupted Priests): absorbed unwounded.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_CORRUPTED_PRIESTS]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    attach_protection(&mut state);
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
    assert!(!state.players[0].units[0].wounded, "4 ColdFire must not wound Peasants with Banner of Protection");
    assert!(state.players[0].units[0].used_resistance_this_combat);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // Physical 4 (Prowlers): wounds normally (not resisted), absorbs all 4 damage.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_PROWLERS]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    attach_protection(&mut state);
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
    assert!(state.players[0].units[0].wounded, "4 Physical must still wound Peasants with Banner of Protection");
    assert!(!state.players[0].units[0].used_resistance_this_combat);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // Detaching Banner of Protection immediately removes ColdFire resistance.
    let (mut state, mut undo) = setup_assign_damage_combat(&[ENEMY_CORRUPTED_PRIESTS]);
    push_unit(&mut state, UNIT_0, UNIT_PEASANTS);
    attach_protection(&mut state);
    state.players[0].attached_banners.clear();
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
        "Detaching Banner of Protection must immediately remove ColdFire resistance"
    );
}
