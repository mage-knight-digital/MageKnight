use super::*;
use mk_data::cards::{CARD_CALL_TO_ARMS, CARD_EXPOSE, CARD_MARCH, CARD_RAGE, CARD_WOUND};
use mk_data::enemies::{
    ENEMY_BLOOD_DEMON, ENEMY_CRYSTAL_SPRITES, ENEMY_DIGGERS, ENEMY_ELEMENTAL_PRIESTS,
    ENEMY_GUARDSMEN, ENEMY_HEROES, ENEMY_ICE_MAGES, ENEMY_IRONCLADS, ENEMY_MEDUSA, ENEMY_MINOTAUR,
    ENEMY_MUMMY, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_SUMMONERS, ENEMY_ORC_TRACKER,
    ENEMY_ORC_WAR_BEASTS, ENEMY_PROWLERS, ENEMY_SHADOW, ENEMY_WOLF_RIDERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::units::{
    UNIT_ALTEM_GUARDIANS, UNIT_ALTEM_MAGES, UNIT_AMOTEP_FREEZERS, UNIT_CATAPULTS,
    UNIT_DELPHANA_MASTERS, UNIT_FIRE_GOLEMS, UNIT_FIRE_MAGES, UNIT_FORESTERS, UNIT_GUARDIAN_GOLEMS,
    UNIT_HERBALIST, UNIT_HERO_BLUE, UNIT_HERO_GREEN, UNIT_HERO_RED, UNIT_HERO_WHITE,
    UNIT_ILLUSIONISTS, UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_RED_CAPE_MONKS, UNIT_SCOUTS,
    UNIT_SHOCKTROOPS, UNIT_SORCERERS, UNIT_THUGS, UNIT_UTEM_CROSSBOWMEN, UNIT_UTEM_SWORDSMEN,
};

// =========================================================================
// Unit recruitment
// =========================================================================

#[test]
fn recruit_unit_enumerated_at_village() {
    let mut state = setup_village_recruit();
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let legal = enumerate_legal_actions(&state, 0);

    let recruits: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect();
    assert!(
        !recruits.is_empty(),
        "should enumerate RecruitUnit actions at village"
    );
    // peasants(4), foresters(5), herbalist(3) all available at village
    assert_eq!(recruits.len(), 3, "all 3 village units should be recruitable");
}

#[test]
fn recruit_unit_still_enumerated_after_interaction_commits_action() {
    let mut state = setup_village_recruit();
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let legal = enumerate_legal_actions(&state, 0);

    assert!(
        legal.actions
            .iter()
            .any(|a| matches!(a, LegalAction::RecruitUnit { .. })),
        "Recruitment should remain available inside the interaction window"
    );
}

#[test]
fn contract_recruit_unit_at_village() {
    let state = setup_village_recruit();
    let undo = UndoStack::new();
    assert_all_executable(&state, &undo, 0);
}

#[test]
fn recruit_deducts_influence_and_creates_unit() {
    let mut state = setup_village_recruit();
    let mut undo = UndoStack::new();

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Find peasants recruit action (cost=4 at rep 0)
    let peasant_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS))
        .expect("peasants should be recruitable");

    let influence_before = state.players[0].influence_points;
    let units_before = state.players[0].units.len();
    let offer_len_before = state.offers.units.len();

    let result = apply_legal_action(&mut state, &mut undo, 0, peasant_action, legal.epoch);
    assert!(result.is_ok());

    assert_eq!(
        state.players[0].influence_points,
        influence_before - 4,
        "peasants cost 4 influence at rep 0"
    );
    assert_eq!(
        state.players[0].units.len(),
        units_before + 1,
        "should have one more unit"
    );
    assert_eq!(
        state.players[0].units.last().unwrap().unit_id.as_str(),
        UNIT_PEASANTS
    );
    assert_eq!(
        state.offers.units.len(),
        offer_len_before - 1,
        "unit removed from offer"
    );
}

#[test]
fn recruit_undo_restores_state() {
    let mut state = setup_village_recruit();
    let mut undo = UndoStack::new();

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let peasant_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS))
        .expect("peasants should be recruitable");

    let state_before = state.clone();

    let result = apply_legal_action(&mut state, &mut undo, 0, peasant_action, legal.epoch);
    assert!(result.is_ok());
    assert_eq!(state.players[0].units.len(), 1, "unit added after recruit");

    // Undo should restore state (except epoch)
    let undo_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let undo_action = undo_legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Undo))
        .expect("Undo should be available");
    let undo_result = apply_legal_action(&mut state, &mut undo, 0, undo_action, undo_legal.epoch);
    assert!(undo_result.is_ok());
    assert_eq!(
        state.players[0].units.len(),
        state_before.players[0].units.len(),
        "units restored after undo"
    );
    assert_eq!(
        state.players[0].influence_points,
        state_before.players[0].influence_points,
        "influence restored after undo"
    );
    assert_eq!(
        state.offers.units.len(),
        state_before.offers.units.len(),
        "offer restored after undo"
    );
}

#[test]
fn no_recruit_at_burned_village() {
    let mut state = setup_village_recruit();
    let hex = state.map.hexes.get_mut("0,0").unwrap();
    hex.site.as_mut().unwrap().is_burned = true;

    let legal = enumerate_legal_actions(&state, 0);
    let recruits: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect();
    assert!(recruits.is_empty(), "no recruitment at burned village");
}

// =========================================================================
// Unit Activation
// =========================================================================

#[test]
fn peasant_noncombat_abilities_enumerated() {
    let state = setup_unit_activation();
    let legal = enumerate_legal_actions(&state, 0);

    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();
    // Peasants outside combat: Influence(2) and Move(2) only (not Attack/Block which are combat)
    assert_eq!(activations.len(), 2, "peasant should have 2 non-combat abilities");
}

#[test]
fn spent_unit_no_activations() {
    let mut state = setup_unit_activation();
    state.players[0].units[0].state = UnitState::Spent;
    let legal = enumerate_legal_actions(&state, 0);

    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();
    assert!(activations.is_empty(), "spent unit should have no activations");
}

#[test]
fn wounded_unit_no_activations() {
    let mut state = setup_unit_activation();
    state.players[0].units[0].wounded = true;
    let legal = enumerate_legal_actions(&state, 0);

    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();
    assert!(activations.is_empty(), "wounded unit should have no activations");
}

#[test]
fn activate_move_adds_move_points() {
    let mut state = setup_unit_activation();
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Find the Move ability (ability_index=3 for peasants: Attack, Block, Influence, Move)
    let move_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 3, .. }))
        .expect("peasant Move ability should be available");

    let move_before = state.players[0].move_points;
    let result = apply_legal_action(&mut state, &mut undo, 0, move_action, legal.epoch);
    assert!(result.is_ok());

    assert_eq!(state.players[0].move_points, move_before + 2, "peasant move adds 2");
    assert_eq!(state.players[0].units[0].state, UnitState::Spent, "unit should be spent");
}

#[test]
fn activate_influence_adds_influence_points() {
    let mut state = setup_unit_activation();
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Find the Influence ability (ability_index=2 for peasants)
    let inf_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 2, .. }))
        .expect("peasant Influence ability should be available");

    let inf_before = state.players[0].influence_points;
    let result = apply_legal_action(&mut state, &mut undo, 0, inf_action, legal.epoch);
    assert!(result.is_ok());

    assert_eq!(state.players[0].influence_points, inf_before + 2, "peasant influence adds 2");
    assert_eq!(state.players[0].units[0].state, UnitState::Spent, "unit should be spent");
}

#[test]
fn activate_unit_undo_restores_state() {
    let mut state = setup_unit_activation();
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let move_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 3, .. }))
        .expect("peasant Move ability should be available");

    let state_before = state.clone();
    let _ = apply_legal_action(&mut state, &mut undo, 0, move_action, legal.epoch);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);

    // Undo
    let undo_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let undo_action = undo_legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Undo))
        .expect("Undo should be available");
    let _ = apply_legal_action(&mut state, &mut undo, 0, undo_action, undo_legal.epoch);

    assert_eq!(state.players[0].units[0].state, UnitState::Ready, "unit should be ready after undo");
    assert_eq!(
        state.players[0].move_points,
        state_before.players[0].move_points,
        "move points restored after undo"
    );
}

#[test]
fn combat_unit_attack_in_attack_phase() {
    let mut state = setup_unit_activation();
    // Enter combat
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions(&state, 0);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    // Peasant in Attack phase: Attack(2, Phys) at index 0 should be available
    assert!(
        activations.iter().any(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 0, .. })),
        "Attack ability (index 0) should be available in Attack phase"
    );
    // Block (index 1) should NOT be available in Attack phase
    assert!(
        !activations.iter().any(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 1, .. })),
        "Block ability should not be available in Attack phase"
    );
    // Move/Influence (indices 2,3) should NOT be available in combat
    assert!(
        !activations.iter().any(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 2, .. })),
        "Influence should not be available in combat"
    );
}

#[test]
fn combat_block_in_block_phase() {
    let mut state = setup_unit_activation();
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions(&state, 0);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    // Only Block (index 1) should be available
    assert_eq!(activations.len(), 1);
    assert!(matches!(activations[0], LegalAction::ActivateUnit { ability_index: 1, .. }));
}

#[test]
fn units_not_allowed_in_dungeon_combat() {
    let mut state = setup_unit_activation();
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().units_allowed = false;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions(&state, 0);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    assert!(activations.is_empty(), "no unit activations when units_allowed=false");
}

#[test]
fn activate_attack_updates_accumulator() {
    let mut state = setup_unit_activation();
    let mut undo = UndoStack::new();

    // Enter combat in Attack phase
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let atk_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 0, .. }))
        .expect("Attack ability should be available");

    let result = apply_legal_action(&mut state, &mut undo, 0, atk_action, legal.epoch);
    assert!(result.is_ok());

    let acc = &state.players[0].combat_accumulator.attack;
    assert_eq!(acc.normal, 2, "peasant attack 2 added to normal");
    assert_eq!(acc.normal_elements.physical, 2, "physical element");
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
}

#[test]
fn mana_costed_ability_requires_mana() {
    let mut state = setup_game(vec![CARD_MARCH]);
    // Add a guardian golem unit
    use mk_types::ids::UnitInstanceId;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_2"),
        unit_id: mk_types::ids::UnitId::from(UNIT_GUARDIAN_GOLEMS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    // No mana available initially
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();
    state.source.dice.clear();

    // Enter combat in Block phase
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions(&state, 0);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    // Only free Block(2, Phys) at index 1 should be available
    // Mana-costed Block(4, Fire) at index 2 (red) and Block(4, Ice) at index 3 (blue) should be blocked
    assert_eq!(activations.len(), 1, "only free block should be available without mana");
    assert!(matches!(activations[0], LegalAction::ActivateUnit { ability_index: 1, .. }));

    // Now give red mana
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    let legal2 = enumerate_legal_actions(&state, 0);
    let activations2: Vec<_> = legal2
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    // Now Block(2, Phys) and Block(4, Fire) should both be available
    assert_eq!(activations2.len(), 2, "free block + red-costed block");
}

#[test]
fn activate_mana_costed_consumes_mana() {
    let mut state = setup_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();

    // Add guardian golem + red mana
    use mk_types::ids::UnitInstanceId;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_2"),
        unit_id: mk_types::ids::UnitId::from(UNIT_GUARDIAN_GOLEMS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Find the mana-costed Fire Block (ability_index=2)
    let fire_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 2, .. }))
        .expect("Fire Block should be available with red mana");

    assert_eq!(state.players[0].pure_mana.len(), 1, "should have 1 mana token");
    let result = apply_legal_action(&mut state, &mut undo, 0, fire_block, legal.epoch);
    assert!(result.is_ok());

    assert!(state.players[0].pure_mana.is_empty(), "mana consumed");
    assert_eq!(state.players[0].combat_accumulator.block, 4, "block 4 added");
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 4, "fire element");
}

#[test]
fn heal_ability_removes_wounds() {
    let mut state = setup_game(vec![CARD_WOUND, CARD_WOUND, CARD_MARCH]);
    let mut undo = UndoStack::new();

    // Add magic familiars unit (has Heal(2) at index 3, free)
    use mk_types::ids::UnitInstanceId;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_3"),
        unit_id: mk_types::ids::UnitId::from(UNIT_MAGIC_FAMILIARS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let heal_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 3, .. }))
        .expect("Heal ability should be available with wounds in hand");

    let result = apply_legal_action(&mut state, &mut undo, 0, heal_action, legal.epoch);
    assert!(result.is_ok());

    let wound_count = state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
    assert_eq!(wound_count, 0, "both wounds healed by Heal(2)");
    assert_eq!(state.players[0].hand.len(), 1, "only march remains");
}

#[test]
fn heal_ability_not_available_without_wounds() {
    let mut state = setup_game(vec![CARD_MARCH]);
    use mk_types::ids::UnitInstanceId;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_3"),
        unit_id: mk_types::ids::UnitId::from(UNIT_MAGIC_FAMILIARS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let heal = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 3, .. }));
    assert!(heal.is_none(), "Heal should not be available without wounds in hand");
}

#[test]
fn contract_test_unit_activations() {
    let state = setup_unit_activation();
    let undo = UndoStack::new();
    assert_all_executable(&state, &undo, 0);
}

// --- Fortification restriction ---

#[test]
fn ranged_blocked_at_fortified_site_in_rangedsiege() {
    // Utem Crossbowmen have: Attack(3, Phys), Block(3, Phys), RangedAttack(2, Phys)
    let mut state = setup_game(vec![CARD_MARCH]);
    use mk_types::ids::UnitInstanceId;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_xbow"),
        unit_id: mk_types::ids::UnitId::from(UNIT_UTEM_CROSSBOWMEN),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Combat at fortified site, RangedSiege phase
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        is_at_fortified_site: true,
        ..CombatState::default()
    }));

    let legal = enumerate_legal_actions(&state, 0);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    // Ranged (index 2) should be BLOCKED at fortified in RangedSiege
    assert!(
        !activations.iter().any(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 2, .. })),
        "RangedAttack should be blocked at fortified site in RangedSiege"
    );
    // No combat abilities should be available (Attack is Attack-phase only, Block is Block-phase only)
    assert!(activations.is_empty(), "no unit abilities available: ranged blocked by fort, attack/block wrong phase");
}

#[test]
fn siege_allowed_at_fortified_site_in_rangedsiege() {
    // Catapults have: Siege(3, Phys), Siege(5, Fire)[red], Siege(5, Ice)[blue]
    let mut state = setup_game(vec![CARD_MARCH]);
    use mk_types::ids::UnitInstanceId;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_cat"),
        unit_id: mk_types::ids::UnitId::from(UNIT_CATAPULTS),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        is_at_fortified_site: true,
        ..CombatState::default()
    }));

    // No mana, so only the free Siege(3, Phys) at index 0
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();
    state.source.dice.clear();

    let legal = enumerate_legal_actions(&state, 0);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    assert_eq!(activations.len(), 1, "free siege should be available at fortified site");
    assert!(matches!(activations[0], LegalAction::ActivateUnit { ability_index: 0, .. }));
}

#[test]
fn ranged_and_siege_at_fortified_with_mana() {
    // Catapults at fortified site with red mana — siege ok, ranged not applicable (catapults don't have ranged)
    // Use fire_golems: Attack(3, Phys), Block(3, Phys), RangedAttack(4, Fire)[red]
    let mut state = setup_game(vec![CARD_MARCH]);
    use mk_types::ids::UnitInstanceId;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_fg"),
        unit_id: mk_types::ids::UnitId::from(UNIT_FIRE_GOLEMS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Give red mana
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    // Fortified, RangedSiege
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        is_at_fortified_site: true,
        ..CombatState::default()
    }));

    let legal = enumerate_legal_actions(&state, 0);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    // Fire Golems: Attack(index 0) → Attack phase only → no.
    // Block(index 1) → Block phase only → no.
    // RangedAttack(index 2, red mana) → fortified blocks ranged → no.
    assert!(activations.is_empty(), "ranged blocked at fortified even with mana, attack/block wrong phase");

    // Now test in Attack phase at fortified — ranged allowed even at fortified site
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let legal2 = enumerate_legal_actions(&state, 0);
    let activations2: Vec<_> = legal2
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();

    // Attack(index 0, free) + RangedAttack(index 2, red mana) both available in Attack phase
    assert_eq!(activations2.len(), 2, "attack + ranged available in Attack phase at fortified");
}

// --- Multi-unit same-phase contributions ---

#[test]
fn two_units_both_contribute_in_attack_phase() {
    let mut state = setup_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    use mk_types::ids::UnitInstanceId;

    // Add two peasant units
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_a"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_b"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Both units should have Attack available
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let activations: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();
    assert_eq!(activations.len(), 2, "two peasants = two Attack activations");

    // Activate first unit
    let first = activations[0].clone();
    let result = apply_legal_action(&mut state, &mut undo, 0, &first, legal.epoch);
    assert!(result.is_ok());
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2, "first peasant: 2 attack");

    // Activate second unit
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let activations2: Vec<_> = legal2
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ActivateUnit { .. }))
        .collect();
    assert_eq!(activations2.len(), 1, "one peasant left to activate");

    let second = activations2[0].clone();
    let result2 = apply_legal_action(&mut state, &mut undo, 0, &second, legal2.epoch);
    assert!(result2.is_ok());
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4, "both peasants: 2+2=4 attack");
}

// --- Elemental tracking across unit activations ---

#[test]
fn elemental_values_tracked_across_unit_activations() {
    let mut state = setup_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    use mk_types::ids::UnitInstanceId;

    // Add guardian golem (Attack 2 Phys, Block 2 Phys, Block 4 Fire [red], Block 4 Ice [blue])
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_golem"),
        unit_id: mk_types::ids::UnitId::from(UNIT_GUARDIAN_GOLEMS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Also add a red cape monk (Attack 3 Phys, Block 3 Phys, Attack 4 Fire [red], Block 4 Fire [red])
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_monk"),
        unit_id: mk_types::ids::UnitId::from(UNIT_RED_CAPE_MONKS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Give red mana for mana-costed abilities
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    // Combat in Attack phase
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Activate guardian golem Attack(2, Physical) — ability_index 0
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let golem_atk = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
            if unit_instance_id.as_str() == "unit_golem"))
        .expect("golem attack should be available");
    let _ = apply_legal_action(&mut state, &mut undo, 0, golem_atk, legal.epoch);

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 0);

    // Activate red cape monk Attack 4 Fire (ability_index 2, mana-costed red)
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let monk_fire = legal2
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
            if unit_instance_id.as_str() == "unit_monk"))
        .expect("monk fire attack should be available");
    let _ = apply_legal_action(&mut state, &mut undo, 0, monk_fire, legal2.epoch);

    // Golem contributed 2 physical normal, monk contributed 4 fire normal
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6, "2 phys + 4 fire = 6 total normal");
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 2, "physical from golem");
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 4, "fire from monk");
}

#[test]
fn block_elemental_values_from_multiple_units() {
    let mut state = setup_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    use mk_types::ids::UnitInstanceId;

    // Peasant: Block 2 Phys at index 1
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_p"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Guardian Golems: Block 4 Fire at index 2 (red mana)
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from("unit_g"),
        unit_id: mk_types::ids::UnitId::from(UNIT_GUARDIAN_GOLEMS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Give red mana for guardian golem fire block
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate peasant Block(2, Phys) — index 1
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let peasant_blk = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
            if unit_instance_id.as_str() == "unit_p"))
        .expect("peasant block should be available");
    let _ = apply_legal_action(&mut state, &mut undo, 0, peasant_blk, legal.epoch);

    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 2);

    // Activate guardian golem Fire Block(4, Fire) — index 2, costs red
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let golem_fire_blk = legal2
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
            if unit_instance_id.as_str() == "unit_g"))
        .expect("golem fire block should be available");
    let _ = apply_legal_action(&mut state, &mut undo, 0, golem_fire_blk, legal2.epoch);

    assert_eq!(state.players[0].combat_accumulator.block, 6, "2 phys + 4 fire = 6 total block");
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 2, "physical from peasant");
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 4, "fire from golem");
}

// =========================================================================
// Tier 1 complex unit abilities
// =========================================================================

#[test]
fn herbalist_gain_green_mana() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_HERBALIST, "unit_herb");
    state.players[0].pure_mana.clear();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Herbalist ability index 2 = GainMana { color: Green }
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_herb"
    )).expect("GainMana should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
}

#[test]
fn herbalist_ready_unit_auto() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_HERBALIST, "unit_herb");
    // Add a spent peasant at level 1 (within max_level=2)
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_peas"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Spent,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Herbalist ability index 1 = ReadyUnit { max_level: 2 }
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_herb"
    )).expect("ReadyUnit should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    // Peasant should now be Ready again (auto-readied since only 1 eligible)
    let peasant = state.players[0].units.iter().find(|u| u.instance_id.as_str() == "unit_peas").unwrap();
    assert_eq!(peasant.state, UnitState::Ready);
}

#[test]
fn herbalist_ready_unit_not_enumerated_when_no_eligible() {
    let (state, undo) = setup_complex_unit(UNIT_HERBALIST, "unit_herb");
    // No other units are spent, so ReadyUnit should NOT be enumerated
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let ready_action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_herb"
    ));
    assert!(ready_action.is_none(), "ReadyUnit should not be enumerated when no eligible units");
}

#[test]
fn illusionists_gain_white_crystal() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_ILLUSIONISTS, "unit_ill");
    state.players[0].crystals.white = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Illusionists ability index 2 = GainCrystal { color: White }
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_ill"
    )).expect("GainCrystal should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].crystals.white, 1);
}

#[test]
fn fire_mages_gain_mana_and_crystal() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_FIRE_MAGES, "unit_fm");
    state.players[0].pure_mana.clear();
    state.players[0].crystals.red = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Fire Mages ability index 3 = GainManaAndCrystal { color: Red }
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 3, .. }
        if unit_instance_id.as_str() == "unit_fm"
    )).expect("GainManaAndCrystal should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    assert_eq!(state.players[0].crystals.red, 1);
}

#[test]
fn thugs_attack_with_rep_cost() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_THUGS, "unit_thug");
    state.players[0].reputation = 0;
    // Enter combat
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Thugs ability index 1 = AttackWithRepCost { value: 3, element: Physical, rep_change: -1 }
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_thug"
    )).expect("AttackWithRepCost should be available in Attack phase");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 3);
    assert_eq!(state.players[0].reputation, -1);
}

#[test]
fn thugs_influence_with_rep_cost() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_THUGS, "unit_thug");
    state.players[0].reputation = 3;
    state.players[0].influence_points = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Thugs ability index 2 = InfluenceWithRepCost { value: 4, rep_change: -1 }
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_thug"
    )).expect("InfluenceWithRepCost should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].influence_points, 4);
    assert_eq!(state.players[0].reputation, 2);
}

#[test]
fn magic_familiars_move_or_influence_creates_pending() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_MAGIC_FAMILIARS, "unit_mf");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Magic Familiars ability index 2 = MoveOrInfluence { value: 3 }
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_mf"
    )).expect("MoveOrInfluence should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should create a pending choice
    assert!(state.players[0].pending.has_active());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, wound_self: false, .. })
        if options.len() == 2
    ));

    // Unit should be spent
    let mf = state.players[0].units.iter().find(|u| u.instance_id.as_str() == "unit_mf").unwrap();
    assert_eq!(mf.state, UnitState::Spent);
}

#[test]
fn magic_familiars_choose_move() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_MAGIC_FAMILIARS, "unit_mf");
    state.players[0].move_points = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_mf"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Now resolve the pending: choice 0 = GainMove { value: 3 }
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    assert_eq!(state.players[0].move_points, 3);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn magic_familiars_choose_influence() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_MAGIC_FAMILIARS, "unit_mf");
    state.players[0].influence_points = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_mf"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // choice 1 = GainInfluence { value: 3 }
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    assert_eq!(state.players[0].influence_points, 3);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn activate_unit_emits_events_for_choice_ability() {
    use mk_types::events::GameEvent;

    let (mut state, mut undo) = setup_complex_unit(UNIT_MAGIC_FAMILIARS, "unit_mf");
    state.players[0].move_points = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_mf"
    )).unwrap();

    // Step 1: ActivateUnit should emit UnitActivated even though it creates a pending choice
    let result = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch).unwrap();
    let activated_event = result.events.iter().find(|e| matches!(e, GameEvent::UnitActivated { .. }));
    assert!(activated_event.is_some(), "Should emit UnitActivated event even for choice-based abilities");
    if let Some(GameEvent::UnitActivated { effect_description, .. }) = activated_event {
        assert_eq!(effect_description.as_deref(), Some("Move or Influence 3"),
            "Should describe the ability type");
    }

    // Step 2: ResolveChoice should emit ChoiceResolved with what was chosen
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let result2 = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch).unwrap();
    let choice_event = result2.events.iter().find(|e| matches!(e, GameEvent::ChoiceResolved { .. }));
    assert!(choice_event.is_some(), "Should emit ChoiceResolved event");
    if let Some(GameEvent::ChoiceResolved { chosen_description, .. }) = choice_event {
        assert_eq!(chosen_description.as_deref(), Some("Move 3"),
            "Should describe the chosen option");
    }
}

#[test]
fn activate_unit_emits_event_for_immediate_ability() {
    use mk_types::events::GameEvent;

    // Herbalist ability 2 = GainMana { color: Green } (immediate, no choice)
    let (mut state, mut undo) = setup_complex_unit(UNIT_HERBALIST, "unit_herb");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_herb"
    )).unwrap();

    let result = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch).unwrap();
    let activated_event = result.events.iter().find(|e| matches!(e, GameEvent::UnitActivated { .. }));
    assert!(activated_event.is_some(), "Should emit UnitActivated event for immediate ability");
    if let Some(GameEvent::UnitActivated { effect_description, .. }) = activated_event {
        assert_eq!(effect_description.as_deref(), Some("Gain Green Mana"),
            "Should describe the effect");
    }
}

#[test]
fn utem_swordsmen_attack_phase_grants_only_attack_and_wounds_self() {
    const UNIT_INST: &str = "unit_us";
    const ATTACK_OR_BLOCK_ABILITY_INDEX: usize = 2;

    let (mut state, mut undo) = setup_complex_unit(UNIT_UTEM_SWORDSMEN, UNIT_INST);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit {
                    unit_instance_id,
                    ability_index: ATTACK_OR_BLOCK_ABILITY_INDEX,
                } if unit_instance_id.as_str() == UNIT_INST
            )
        })
        .expect("AttackOrBlockWoundSelf should be available in Attack phase")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    // Attack phase builds a single-option UnitAbilityChoice with GainAttack and wound_self=true.
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, wound_self: true, .. })
        if options.as_slice() == [mk_types::pending::UnitAbilityChoiceOption::GainAttack {
            value: 6,
            element: Element::Physical,
        }]
    ));
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let offered: Vec<usize> = legal2
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(*choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(offered, vec![0], "only Attack 6 (index 0) should be offered in Attack phase");

    let undo_depth_before = undo.depth();
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 1 },
            legal2.epoch,
        )
        .is_err(),
        "out-of-range choice index must be rejected"
    );
    assert_eq!(undo.depth(), undo_depth_before, "rejected choice must not mutate undo stack");
    assert!(state.players[0].pending.has_active());

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        legal2.epoch,
    )
    .unwrap();
    assert_eq!(undo.depth(), undo_depth_before + 1);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 6);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
    let us = state.players[0]
        .units
        .iter()
        .find(|u| u.instance_id.as_str() == UNIT_INST)
        .unwrap();
    assert_eq!(us.state, UnitState::Spent);
    assert!(us.wounded);
    assert!(!state.players[0].pending.has_active());

    // A UnitAbilityChoice containing both GainAttack and GainBlock in Attack phase
    // must enumerate only GainAttack and reject GainBlock without mutating state or undo.
    let (mut pending_state, mut pending_undo) = setup_complex_unit(UNIT_UTEM_SWORDSMEN, UNIT_INST);
    pending_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    pending_state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
        unit_instance_id: UnitInstanceId::from(UNIT_INST),
        options: vec![
            mk_types::pending::UnitAbilityChoiceOption::GainAttack {
                value: 6,
                element: Element::Physical,
            },
            mk_types::pending::UnitAbilityChoiceOption::GainBlock {
                value: 6,
                element: Element::Physical,
            },
        ],
        wound_self: true,
        remaining_choices: 0,
    });

    let pending_legal = enumerate_legal_actions_with_undo(&pending_state, 0, &pending_undo);
    let choices: Vec<usize> = pending_legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(*choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(choices, vec![0], "only Attack 6 (index 0) should be offered in Attack phase");

    let err = apply_legal_action(
        &mut pending_state,
        &mut pending_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        pending_legal.epoch,
    );
    assert!(err.is_err(), "Block 6 must be rejected in Attack phase");
    assert_eq!(pending_undo.depth(), 0, "rejected choice must not mutate undo stack");
    assert!(
        pending_state.players[0].pending.has_active(),
        "rejected choice must leave pending intact"
    );
    assert_eq!(pending_state.players[0].combat_accumulator.block, 0);
    assert!(!pending_state.players[0].units[0].wounded);

    let pending_legal2 = enumerate_legal_actions_with_undo(&pending_state, 0, &pending_undo);
    apply_legal_action(
        &mut pending_state,
        &mut pending_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        pending_legal2.epoch,
    )
    .unwrap();
    assert_eq!(pending_undo.depth(), 1, "accepted choice should save undo snapshot");
    assert_eq!(pending_state.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(pending_state.players[0].combat_accumulator.block, 0);
    assert!(pending_state.players[0].units[0].wounded);
    assert!(!pending_state.players[0].pending.has_active());
}

#[test]
fn utem_swordsmen_block_phase_only_grants_block_and_rejects_attack() {
    const UNIT_INST: &str = "unit_us";
    const ATTACK_OR_BLOCK_ABILITY_INDEX: usize = 2;

    // 1. Activating recruited Utem Swordsmen ability 2 in Block phase builds a
    //    single-option UnitAbilityChoice with GainBlock (wounding self), never GainAttack.
    let (mut state, mut undo) = setup_complex_unit(UNIT_UTEM_SWORDSMEN, UNIT_INST);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let activate = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit {
                    unit_instance_id,
                    ability_index: ATTACK_OR_BLOCK_ABILITY_INDEX,
                } if unit_instance_id.as_str() == UNIT_INST
            )
        })
        .expect("AttackOrBlockWoundSelf should be available in Block phase")
        .clone();

    apply_legal_action(&mut state, &mut undo, 0, &activate, legal.epoch).unwrap();

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, wound_self: true, .. })
        if options.as_slice() == [mk_types::pending::UnitAbilityChoiceOption::GainBlock {
            value: 6,
            element: Element::Physical,
        }]
    ));
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let offered: Vec<usize> = legal2
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(*choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(offered, vec![0], "only Block 6 (index 0) should be offered in Block phase");

    let undo_depth_before = undo.depth();
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 1 },
            legal2.epoch,
        )
        .is_err(),
        "out-of-range choice index must be rejected"
    );
    assert_eq!(undo.depth(), undo_depth_before, "rejected choice must not mutate undo stack");
    assert!(state.players[0].pending.has_active());

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        legal2.epoch,
    )
    .unwrap();
    assert_eq!(undo.depth(), undo_depth_before + 1);
    assert_eq!(state.players[0].combat_accumulator.block, 6);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 6);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    let us = state.players[0]
        .units
        .iter()
        .find(|u| u.instance_id.as_str() == UNIT_INST)
        .unwrap();
    assert_eq!(us.state, UnitState::Spent);
    assert!(us.wounded);
    assert!(!state.players[0].pending.has_active());

    // 2. A UnitAbilityChoice containing both GainAttack and GainBlock in Block phase
    //    must enumerate only GainBlock, reject GainAttack without mutating state or undo,
    //    and resolve GainBlock while wounding the unit.
    let (mut pending_state, mut pending_undo) = setup_complex_unit(UNIT_UTEM_SWORDSMEN, UNIT_INST);
    pending_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    pending_state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
        unit_instance_id: UnitInstanceId::from(UNIT_INST),
        options: vec![
            mk_types::pending::UnitAbilityChoiceOption::GainAttack {
                value: 6,
                element: Element::Physical,
            },
            mk_types::pending::UnitAbilityChoiceOption::GainBlock {
                value: 6,
                element: Element::Physical,
            },
        ],
        wound_self: true,
        remaining_choices: 0,
    });

    let pending_legal = enumerate_legal_actions_with_undo(&pending_state, 0, &pending_undo);
    let choices: Vec<usize> = pending_legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(*choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(choices, vec![1], "only Block 6 (index 1) should be offered in Block phase");

    let err = apply_legal_action(
        &mut pending_state,
        &mut pending_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        pending_legal.epoch,
    );
    assert!(err.is_err(), "Attack 6 must be rejected in Block phase");
    assert_eq!(pending_undo.depth(), 0, "rejected choice must not mutate undo stack");
    assert!(
        pending_state.players[0].pending.has_active(),
        "rejected choice must leave pending intact"
    );
    assert_eq!(pending_state.players[0].combat_accumulator.attack.normal, 0);
    assert!(!pending_state.players[0].units[0].wounded);

    let pending_legal2 = enumerate_legal_actions_with_undo(&pending_state, 0, &pending_undo);
    apply_legal_action(
        &mut pending_state,
        &mut pending_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        pending_legal2.epoch,
    )
    .unwrap();
    assert_eq!(pending_undo.depth(), 1, "accepted choice should save undo snapshot");
    assert_eq!(pending_state.players[0].combat_accumulator.block, 6);
    assert_eq!(pending_state.players[0].combat_accumulator.attack.normal, 0);
    assert!(pending_state.players[0].units[0].wounded);
    assert!(!pending_state.players[0].pending.has_active());
}

#[test]
fn unit_ability_choice_rejects_attack_and_block_outside_their_phases() {
    const UNIT_INST: &str = "unit_us";

    for combat_phase in [Some(CombatPhase::RangedSiege), Some(CombatPhase::AssignDamage), None] {
        let (mut state, mut undo) = setup_complex_unit(UNIT_UTEM_SWORDSMEN, UNIT_INST);
        state.combat = combat_phase.map(|phase| {
            Box::new(CombatState {
                phase,
                ..CombatState::default()
            })
        });
        state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
            unit_instance_id: UnitInstanceId::from(UNIT_INST),
            options: vec![
                mk_types::pending::UnitAbilityChoiceOption::GainAttack {
                    value: 6,
                    element: Element::Physical,
                },
                mk_types::pending::UnitAbilityChoiceOption::GainBlock {
                    value: 6,
                    element: Element::Physical,
                },
            ],
            wound_self: true,
            remaining_choices: 0,
        });

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal
                .actions
                .iter()
                .all(|a| !matches!(a, LegalAction::ResolveChoice { .. })),
            "neither GainAttack nor GainBlock should be enumerated in phase {combat_phase:?}"
        );

        for choice_index in [0, 1] {
            let err = apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index },
                legal.epoch,
            );
            assert!(
                err.is_err(),
                "option {choice_index} must be rejected in phase {combat_phase:?}"
            );
            assert_eq!(undo.depth(), 0, "rejected choice must not mutate undo stack");
            assert!(state.players[0].pending.has_active());
        }
    }
}

#[test]
fn altem_guardians_grant_all_resistances() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_ALTEM_GUARDIANS, "unit_ag");
    assert!(state.active_modifiers.is_empty());

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Altem Guardians ability index 2 = GrantAllResistances
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_ag"
    )).expect("GrantAllResistances should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    assert_eq!(state.active_modifiers.len(), 1);
    let m = &state.active_modifiers[0];
    assert_eq!(m.duration, mk_types::modifier::ModifierDuration::Turn);
    assert!(matches!(m.scope, mk_types::modifier::ModifierScope::AllUnits));
    match &m.effect {
        mk_types::modifier::ModifierEffect::GrantResistances { resistances } => {
            assert_eq!(resistances.len(), 3);
            assert!(resistances.contains(&ResistanceElement::Physical));
            assert!(resistances.contains(&ResistanceElement::Fire));
            assert!(resistances.contains(&ResistanceElement::Ice));
        }
        other => panic!("Expected GrantResistances, got {:?}", other),
    }
}

#[test]
fn rep_cost_clamped_at_minus_seven() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_THUGS, "unit_thug");
    state.players[0].reputation = -7;
    state.players[0].influence_points = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_thug"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    assert_eq!(state.players[0].reputation, -7, "Reputation should clamp at -7");
    assert_eq!(state.players[0].influence_points, 4);
}

#[test]
fn attack_or_block_available_in_block_phase() {
    let (mut state, undo) = setup_complex_unit(UNIT_UTEM_SWORDSMEN, "unit_us");
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_us"
    ));
    assert!(action.is_some(), "AttackOrBlockWoundSelf should be available in Block phase");
}

#[test]
fn attack_with_rep_cost_only_in_attack_phase() {
    let (mut state, undo) = setup_complex_unit(UNIT_THUGS, "unit_thug");
    state.combat = Some(Box::new(CombatState::default()));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // AttackWithRepCost should NOT be available in Block phase
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_thug"
    ));
    assert!(action.is_none(), "AttackWithRepCost should NOT be in Block phase");
}

// =========================================================================
// SelectCombatEnemy unit abilities
// =========================================================================

#[test]
fn illusionists_cancel_attack_auto_resolves_single_enemy() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_ILLUSIONISTS, "unit_ill", &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    // Give white mana for the cancel attack ability (ability_index 1, costs white)
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_ill"
    )).expect("cancel attack should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Single enemy → auto-resolve, no pending
    assert!(!state.players[0].pending.has_active());
    // Should have EnemySkipAttack modifier
    assert!(state.active_modifiers.iter().any(|m|
        matches!(m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
    ));
    // Unit should be spent
    let unit = state.players[0].units.iter().find(|u| u.instance_id.as_str() == "unit_ill").unwrap();
    assert_eq!(unit.state, UnitState::Spent);
}

#[test]
fn illusionists_cancel_attack_excludes_fortified() {
    // Diggers have Fortified ability — the only enemy is filtered out, so the
    // cancel is not offered.
    let (mut state, undo) = setup_select_enemy_combat(UNIT_ILLUSIONISTS, "unit_ill", &[ENEMY_DIGGERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    assert!(!illusionists_cancel_offered(&state, &undo));
}

#[test]
fn illusionists_cancel_attack_excludes_arcane_immune() {
    // Shadow has ArcaneImmunity — the only enemy is filtered out.
    let (mut state, undo) = setup_select_enemy_combat(UNIT_ILLUSIONISTS, "unit_ill", &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    assert!(!illusionists_cancel_offered(&state, &undo));
}

#[test]
fn illusionists_cancel_attack_offered_once_fortification_is_nullified() {
    // Eligibility uses active modifiers: once the Diggers lose Fortified,
    // the cancel has a target again and is offered.
    let (mut state, undo) = setup_select_enemy_combat(UNIT_ILLUSIONISTS, "unit_ill", &[ENEMY_DIGGERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let enemy_id = state.combat.as_ref().unwrap().enemies[0].instance_id.as_str().to_string();
    let nullify = mk_types::pending::SelectEnemyTemplate {
        nullify_fortified: true,
        ..mk_types::pending::SelectEnemyTemplate::new()
    };
    crate::select_enemy::apply_select_enemy_effects(
        &mut state,
        0,
        &None,
        &enemy_id,
        &nullify,
        None,
    )
    .unwrap();

    assert!(illusionists_cancel_offered(&state, &undo));
}

fn illusionists_cancel_offered(state: &GameState, undo: &UndoStack) -> bool {
    enumerate_legal_actions_with_undo(state, 0, undo).actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_ill"
    ))
}

#[test]
fn illusionists_cancel_attack_not_offered_without_eligible_enemy() {
    // Diggers are fortified and Shadow is Arcane Immune: the cancel filters
    // out both, so offering it would only waste the White mana and the unit.
    let (mut state, undo) =
        setup_select_enemy_combat(UNIT_ILLUSIONISTS, "unit_ill", &[ENEMY_DIGGERS, ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
            if unit_instance_id.as_str() == "unit_ill"
        )),
        "cancel attack must not be offered when no enemy passes its filters"
    );
}

#[test]
fn illusionists_cancel_attack_multi_enemy_creates_pending() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_ILLUSIONISTS, "unit_ill", &[ENEMY_PROWLERS, ENEMY_ORC_TRACKER]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_ill"
    )).unwrap();

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Multiple eligible → pending
    assert!(state.players[0].pending.has_active());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SelectCombatEnemy { ref eligible_enemy_ids, .. })
        if eligible_enemy_ids.len() == 2
    ));

    // Resolve choice 0
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    assert!(!state.players[0].pending.has_active());
    assert!(state.active_modifiers.iter().any(|m|
        matches!(m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
    ));
}

#[test]
fn select_combat_enemy_invalid_index_preserves_pending_continuation_and_undo() {
    const UNIT_INST: &str = "unit_ill";
    const ENEMY_INST_0: &str = "enemy_0";
    const ENEMY_INST_1: &str = "enemy_1";

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_ILLUSIONISTS, UNIT_INST, &[ENEMY_PROWLERS, ENEMY_ORC_TRACKER]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pure_mana.clear();

    let mut template = mk_types::pending::SelectEnemyTemplate::new();
    template.skip_attack = true;
    state.players[0].pending.active = Some(ActivePending::SelectCombatEnemy {
        unit_instance_id: Some(UnitInstanceId::from(UNIT_INST)),
        card_id: None,
        unit_mana_cost: None,
        eligible_enemy_ids: vec![ENEMY_INST_0.to_string(), ENEMY_INST_1.to_string()],
        template,
        continuation: vec![mk_types::pending::ContinuationEntry {
            effect: mk_types::effect::CardEffect::GainMana {
                color: ManaColor::Red,
                amount: 1,
            },
            source_card_id: Some(CardId::from(CARD_CALL_TO_ARMS)),
        }],
    });

    let epoch_before = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
        epoch_before,
    );
    assert!(err.is_err(), "out-of-range SelectCombatEnemy index must be rejected");
    assert_eq!(undo.depth(), 0, "rejected SelectCombatEnemy must not mutate undo stack");
    assert_eq!(state.action_epoch, epoch_before, "rejected choice must not advance epoch");
    assert!(
        matches!(
            &state.players[0].pending.active,
            Some(ActivePending::SelectCombatEnemy { eligible_enemy_ids, continuation, .. })
            if eligible_enemy_ids.len() == 2 && continuation.len() == 1
        ),
        "rejected choice must leave pending and continuation intact"
    );
    assert!(state.active_modifiers.is_empty());
    assert!(state.players[0].pure_mana.is_empty());

    // Retry with valid index 1 and verify enemy modifier, continuation, and undo snapshot.
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch_before,
    )
    .unwrap();
    assert_eq!(undo.depth(), 1, "accepted SelectCombatEnemy should save undo snapshot");
    assert!(!state.players[0].pending.has_active());
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, mk_types::modifier::ModifierScope::OneEnemy { enemy_id } if enemy_id == ENEMY_INST_1)
    }));
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

#[test]
fn deep_mine_choice_invalid_index_preserves_pending_and_undo() {
    let mut state = setup_game(vec![]);
    let mut undo = UndoStack::new();
    state.players[0].crystals = Default::default();
    state.players[0].pending.active = Some(ActivePending::DeepMineChoice {
        colors: [BasicManaColor::Blue, BasicManaColor::Green]
            .into_iter()
            .collect(),
    });

    let epoch_before = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
        epoch_before,
    );
    assert!(err.is_err(), "out-of-range DeepMineChoice index must be rejected");
    assert_eq!(undo.depth(), 0, "rejected DeepMineChoice must not mutate undo stack");
    assert_eq!(state.action_epoch, epoch_before);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::DeepMineChoice { ref colors }) if colors.len() == 2
    ));
    assert_eq!(state.players[0].crystals.blue, 0);
    assert_eq!(state.players[0].crystals.green, 0);

    // Retry with valid index 0 and verify crystal gain and undo snapshot.
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch_before,
    )
    .unwrap();
    assert_eq!(undo.depth(), 1, "accepted DeepMineChoice should save undo snapshot");
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].crystals.blue, 1);
    assert_eq!(state.players[0].crystals.green, 0);
}

#[test]
fn shocktroops_weaken_applies_armor_and_attack_modifiers() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Weaken = ability_index 1
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_st"
    )).expect("weaken should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have armor -1 and attack -1 modifiers
    let has_armor_mod = state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat: mk_types::modifier::EnemyStat::Armor, amount: -1, .. }
    ));
    let has_attack_mod = state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat: mk_types::modifier::EnemyStat::Attack, amount: -1, .. }
    ));
    assert!(has_armor_mod, "weaken should apply armor -1");
    assert!(has_attack_mod, "weaken should apply attack -1");
}

#[test]
fn shocktroops_weaken_unfiltered_still_offered_against_arcane_immune() {
    // Weaken has no target filters, so an Arcane Immune enemy is still a target.
    let (mut state, undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;

    assert!(shocktroops_weaken_offered(&state, &undo));
}

#[test]
fn shocktroops_weaken_not_offered_once_every_enemy_is_defeated() {
    let (mut state, undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_PROWLERS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.enemies[0].is_defeated = true;

    assert!(!shocktroops_weaken_offered(&state, &undo));
}

fn shocktroops_weaken_offered(state: &GameState, undo: &UndoStack) -> bool {
    enumerate_legal_actions_with_undo(state, 0, undo).actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_st"
    ))
}

#[test]
fn shocktroops_taunt_applies_attack_reduction_and_redirect() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Taunt = ability_index 2
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_st"
    )).expect("taunt should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have attack -3 modifier
    let has_attack_mod = state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat: mk_types::modifier::EnemyStat::Attack, amount: -3, .. }
    ));
    assert!(has_attack_mod, "taunt should apply attack -3");

    // Should have damage redirect
    let combat = state.combat.as_ref().unwrap();
    assert!(combat.damage_redirects.contains_key("enemy_0"), "taunt should set damage redirect");
}

#[test]
fn shocktroops_coordinated_fire_adds_ranged_and_modifier() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // CoordinatedFire = ability_index 0
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
        if unit_instance_id.as_str() == "unit_st"
    )).expect("coordinated fire should be available in RangedSiege");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should add ranged 1
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.physical, 1);
    // Should add UnitAttackBonus modifier excluding the source Shocktroops unit
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::UnitAttackBonus {
                amount: 1,
                exclude_unit_instance_id: Some(id),
            } if id.as_str() == "unit_st"
        )
    }));
}

#[test]
fn coordinated_fire_allowed_in_ranged_and_attack_not_block() {
    let (mut state, undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_PROWLERS]);

    for (phase, expected) in [
        (CombatPhase::RangedSiege, true),
        (CombatPhase::Attack, true),
        (CombatPhase::Block, false),
    ] {
        state.combat.as_mut().unwrap().phase = phase;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let available = legal.actions.iter().any(|a| matches!(a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
            if unit_instance_id.as_str() == "unit_st"
        ));
        assert_eq!(
            available, expected,
            "CoordinatedFire availability mismatch in {:?}",
            phase
        );
    }
}

#[test]
fn coordinated_fire_bonus_enables_ranged_defeat_end_to_end() {
    const SHOCKTROOPS_ID: &str = "unit_st";
    const CROSSBOWMEN_ID: &str = "unit_xb";
    const COORDINATED_FIRE_ABILITY: usize = 0;
    const CROSSBOWMEN_RANGED_ABILITY: usize = 2;

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, SHOCKTROOPS_ID, &[ENEMY_WOLF_RIDERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(CROSSBOWMEN_ID),
        unit_id: UnitId::from(UNIT_UTEM_CROSSBOWMEN),
        level: mk_data::units::get_unit(UNIT_UTEM_CROSSBOWMEN).unwrap().level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // 1. Activate Shocktroops Coordinated Fire (Ranged 1 Physical + UnitAttackBonus +1)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let fire_action = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit {
                    unit_instance_id,
                    ability_index: COORDINATED_FIRE_ABILITY,
                } if unit_instance_id.as_str() == SHOCKTROOPS_ID
            )
        })
        .expect("Coordinated Fire should be legal in RangedSiege")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &fire_action, legal.epoch).unwrap();

    // 2. Activate Utem Crossbowmen Ranged 2 Physical -> boosted to 3 by Coordinated Fire -> total 4
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let xb_action = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit {
                    unit_instance_id,
                    ability_index: CROSSBOWMEN_RANGED_ABILITY,
                } if unit_instance_id.as_str() == CROSSBOWMEN_ID
            )
        })
        .expect("Utem Crossbowmen Ranged should be legal in RangedSiege")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &xb_action, legal.epoch).unwrap();

    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .ranged_elements
            .physical,
        4
    );

    // 3. Target Wolf Riders (armor 4) and verify ResolveAttack is legal and defeats it
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let select_target = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::SubsetSelect { index: 0 }))
        .expect("SubsetSelect should be legal")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &select_target, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve_attack = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveAttack))
        .expect("ResolveAttack should be legal with 4 ranged vs Wolf Riders armor 4")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &resolve_attack, legal.epoch).unwrap();

    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "Wolf Riders should be defeated in RangedSiege"
    );

    // 4. Advance through remaining combat phases to completion
    advance_combat_to_completion(&mut state, &mut undo, 0, false);
}

fn advance_combat_to_completion(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    allow_hero_damage: bool,
) {
    const MAX_COMBAT_STEPS: usize = 10;
    for _ in 0..MAX_COMBAT_STEPS {
        if state.combat.is_none() {
            return;
        }
        let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
        let action = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::EndCombatPhase))
            .or_else(|| {
                allow_hero_damage
                    .then(|| {
                        legal
                            .actions
                            .iter()
                            .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
                    })
                    .flatten()
            })
            .unwrap_or_else(|| {
                let phase = state.combat.as_ref().map(|c| c.phase);
                panic!("Expected combat progression action, remaining phase: {:?}", phase);
            })
            .clone();
        apply_legal_action(state, undo, player_idx, &action, legal.epoch).unwrap();
    }
    let remaining_phase = state.combat.as_ref().map(|c| c.phase);
    panic!(
        "Combat did not finish within {} steps; remaining phase: {:?}",
        MAX_COMBAT_STEPS, remaining_phase
    );
}

fn make_ready_unit(unit_id: &str, instance_id: &str) -> mk_types::state::PlayerUnit {
    crate::make_unit(
        instance_id,
        unit_id,
        mk_data::units::get_unit(unit_id).unwrap().level,
        false,
    )
}

fn push_mana_token(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(mk_types::state::ManaToken {
        color,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn activate_unit_ability(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    unit_instance_id_str: &str,
    target_ability_index: usize,
) {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let action = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit {
                    unit_instance_id,
                    ability_index,
                } if unit_instance_id.as_str() == unit_instance_id_str
                    && *ability_index == target_ability_index
            )
        })
        .unwrap_or_else(|| {
            panic!(
                "Expected ActivateUnit({}, ability {}) to be legal",
                unit_instance_id_str, target_ability_index
            )
        })
        .clone();
    apply_legal_action(state, undo, player_idx, &action, legal.epoch).unwrap();
}

#[test]
fn coordinated_fire_preserves_phase_combat_type_and_element() {
    const SHOCKTROOPS_ID: &str = "unit_st";
    const CATAPULTS_ID: &str = "unit_cat";
    const MONKS_ID: &str = "unit_rcm";
    const COORDINATED_FIRE_ABILITY: usize = 0;
    const CATAPULTS_ICE_SIEGE_ABILITY: usize = 2;
    const MONKS_FIRE_ATTACK_ABILITY: usize = 2;

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, SHOCKTROOPS_ID, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_CATAPULTS, CATAPULTS_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_RED_CAPE_MONKS, MONKS_ID));
    push_mana_token(&mut state, 0, ManaColor::Blue);
    push_mana_token(&mut state, 0, ManaColor::Red);

    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_ID, COORDINATED_FIRE_ABILITY);

    // Catapults Ice Siege (5 Ice + 1 Coordinated Fire = 6 Siege Ice)
    activate_unit_ability(
        &mut state,
        &mut undo,
        0,
        CATAPULTS_ID,
        CATAPULTS_ICE_SIEGE_ABILITY,
    );
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 6);
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .siege_elements
            .ice,
        6
    );
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);

    // Advance to Attack phase; Coordinated Fire bonus must still apply to Melee Fire
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_unit_ability(&mut state, &mut undo, 0, MONKS_ID, MONKS_FIRE_ATTACK_ABILITY);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .fire,
        5
    );
}

#[test]
fn coordinated_fire_applies_to_choice_attacks_bundled_ranged_and_stacks() {
    const SHOCKTROOPS_1_ID: &str = "unit_st_0";
    const SHOCKTROOPS_2_ID: &str = "unit_st_1";
    const SWORDSMEN_ATK_ID: &str = "unit_us_atk";
    const SWORDSMEN_BLK_ID: &str = "unit_us_blk";
    const ALTEM_ATK_ID: &str = "unit_am_atk";
    const ALTEM_BLK_ID: &str = "unit_am_blk";
    const SORCERERS_ID: &str = "unit_sorc";
    const ENEMY_0: &str = "enemy_0";
    const COORDINATED_FIRE_ABILITY: usize = 0;
    const SWORDSMEN_CHOICE_ABILITY: usize = 2;
    const ALTEM_COLDFIRE_ABILITY: usize = 1;
    const SORCERERS_STRIP_FORT_ABILITY: usize = 1;

    // 1. Two Shocktroops stack (+1 + +1 = +2) and boost Sorcerers' bundled_ranged_attack (3 + 2 = 5)
    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, SHOCKTROOPS_1_ID, &[ENEMY_DIGGERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_SHOCKTROOPS, SHOCKTROOPS_2_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_SORCERERS, SORCERERS_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_UTEM_SWORDSMEN, SWORDSMEN_ATK_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_UTEM_SWORDSMEN, SWORDSMEN_BLK_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_ALTEM_MAGES, ALTEM_ATK_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_ALTEM_MAGES, ALTEM_BLK_ID));
    push_mana_token(&mut state, 0, ManaColor::White);

    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_1_ID, COORDINATED_FIRE_ABILITY);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);

    // Second Shocktroops gets +1 from first Shocktroops -> 1 + 1 = 2 (total 3)
    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_2_ID, COORDINATED_FIRE_ABILITY);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);

    // Sorcerers bundled_ranged_attack (3) + 2 = 5 on enemy_0
    activate_unit_ability(
        &mut state,
        &mut undo,
        0,
        SORCERERS_ID,
        SORCERERS_STRIP_FORT_ABILITY,
    );
    let per_enemy = state
        .combat
        .as_ref()
        .unwrap()
        .per_enemy_attack
        .get(ENEMY_0)
        .expect("Sorcerers should record per-enemy ranged attack");
    assert_eq!(per_enemy.ranged, 5);
    assert_eq!(per_enemy.ranged_elements.physical, 5);

    // 2. Block phase: choice-based block options must NOT get UnitAttackBonus
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_unit_ability(&mut state, &mut undo, 0, SWORDSMEN_BLK_ID, SWORDSMEN_CHOICE_ABILITY);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choose_blk = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 }))
        .expect("GainBlock choice should be legal at index 0")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &choose_blk, legal.epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 6);

    activate_unit_ability(&mut state, &mut undo, 0, ALTEM_BLK_ID, ALTEM_COLDFIRE_ABILITY);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choose_cf_blk = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 }))
        .expect("GainColdFireBlock choice should be legal")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &choose_cf_blk, legal.epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 11);
    assert_eq!(state.players[0].combat_accumulator.block_elements.cold_fire, 5);

    // 3. Attack phase: choice-based attack options get +2 stacked UnitAttackBonus
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_unit_ability(&mut state, &mut undo, 0, SWORDSMEN_ATK_ID, SWORDSMEN_CHOICE_ABILITY);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choose_atk = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 }))
        .expect("GainAttack choice should be legal at index 0")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &choose_atk, legal.epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .physical,
        8
    );

    activate_unit_ability(&mut state, &mut undo, 0, ALTEM_ATK_ID, ALTEM_COLDFIRE_ABILITY);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choose_cf_atk = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 }))
        .expect("GainColdFireAttack choice should be legal")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &choose_cf_atk, legal.epoch).unwrap();
    // 8 + (5 base + 2 bonus) = 15
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 15);
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .cold_fire,
        7
    );
}

#[test]
fn coordinated_fire_excludes_self_and_survives_unit_index_shift() {
    const PEASANTS_ID: &str = "unit_p";
    const SHOCKTROOPS_ID: &str = "unit_st";
    const CROSSBOWMEN_ID: &str = "unit_xb";
    const COORDINATED_FIRE_ABILITY: usize = 0;
    const CROSSBOWMEN_RANGED_ABILITY: usize = 2;

    // Order: [peasants (0), shocktroops (1), utem_crossbowmen (2)]
    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_PEASANTS, PEASANTS_ID, &[ENEMY_MEDUSA]);
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_SHOCKTROOPS, SHOCKTROOPS_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_UTEM_CROSSBOWMEN, CROSSBOWMEN_ID));
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;

    // Activate Shocktroops (index 1): ranged = 1, pushes self-excluding UnitAttackBonus
    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_ID, COORDINATED_FIRE_ABILITY);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);

    // Ready Shocktroops and reactivate in the same combat: must NOT buff itself
    state.players[0].units[1].state = UnitState::Ready;
    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_ID, COORDINATED_FIRE_ABILITY);
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged, 2,
        "Shocktroops must exclude itself from its own Coordinated Fire bonus"
    );

    // Destroy Peasants (index 0) via Medusa's Paralyze attack so Shocktroops shifts to 0 and Crossbowmen shifts to 1
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let assign_peasant = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit {
                    unit_instance_id,
                    enemy_index: 0,
                    attack_index: 0,
                } if unit_instance_id.as_str() == PEASANTS_ID
            )
        })
        .expect("AssignDamageToUnit for Peasants should be legal")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &assign_peasant, legal.epoch).unwrap();
    assert_eq!(
        state.players[0].units.len(),
        2,
        "Peasants should be destroyed by Paralyze"
    );
    assert_eq!(state.players[0].units[0].instance_id.as_str(), SHOCKTROOPS_ID);
    assert_eq!(state.players[0].units[1].instance_id.as_str(), CROSSBOWMEN_ID);

    // In Attack phase: Crossbowmen (now index 1) STILL gets +2 from both Coordinated Fire activations
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_unit_ability(
        &mut state,
        &mut undo,
        0,
        CROSSBOWMEN_ID,
        CROSSBOWMEN_RANGED_ABILITY,
    );
    // 2 (from two Coordinated Fire activations) + (2 base + 2 bonus) = 6
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 6);
}

#[test]
fn unit_attack_bonus_respects_player_and_one_unit_scope_and_ignores_non_attack_abilities() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    const SHOCKTROOPS_ID: &str = "unit_st";
    const PEASANTS_P0_ID: &str = "unit_p0";
    const PEASANTS_P1_ID: &str = "unit_p1";
    const CROSSBOWMEN_P1_ID: &str = "unit_xb1";
    const COORDINATED_FIRE_ABILITY: usize = 0;
    const PEASANTS_ATTACK_ABILITY: usize = 0;
    const PEASANTS_BLOCK_ABILITY: usize = 1;
    const PEASANTS_INFLUENCE_ABILITY: usize = 2;
    const PEASANTS_MOVE_ABILITY: usize = 3;
    const CROSSBOWMEN_RANGED_ABILITY: usize = 2;

    // 1. Player scope: Player 0's UnitAttackBonus must not apply to Player 1's units
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    for p in &mut state.players {
        p.units.clear();
    }
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_SHOCKTROOPS, SHOCKTROOPS_ID));
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_PEASANTS, PEASANTS_P0_ID));
    state.players[1]
        .units
        .push(make_ready_unit(UNIT_UTEM_CROSSBOWMEN, CROSSBOWMEN_P1_ID));
    state.players[1]
        .units
        .push(make_ready_unit(UNIT_PEASANTS, PEASANTS_P1_ID));

    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    let mut undo = UndoStack::new();

    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_ID, COORDINATED_FIRE_ABILITY);

    // Block ability of Player 0's Peasants must NOT receive UnitAttackBonus
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_unit_ability(&mut state, &mut undo, 0, PEASANTS_P0_ID, PEASANTS_BLOCK_ABILITY);
    assert_eq!(state.players[0].combat_accumulator.block, 2);

    // Player 1 activating RangedAttack in RangedSiege must NOT receive Player 0's UnitAttackBonus
    state.current_player_index = 1;
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    activate_unit_ability(
        &mut state,
        &mut undo,
        1,
        CROSSBOWMEN_P1_ID,
        CROSSBOWMEN_RANGED_ABILITY,
    );
    assert_eq!(state.players[1].combat_accumulator.attack.ranged, 2);

    // 2. ModifierScope::OneUnit boosts only the targeted unit index
    let p1_id = state.players[1].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("one_unit_atk_bonus"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: p1_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneUnit { unit_index: 1 },
        effect: ModifierEffect::UnitAttackBonus {
            amount: 2,
            exclude_unit_instance_id: None,
        },
        created_at_round: state.round,
        created_by_player_id: p1_id,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_unit_ability(&mut state, &mut undo, 1, PEASANTS_P1_ID, PEASANTS_ATTACK_ABILITY);
    assert_eq!(
        state.players[1].combat_accumulator.attack.normal, 4,
        "OneUnit {{ unit_index: 1 }} should boost Peasants (index 1) from 2 to 4"
    );

    // Non-targeted unit_index 0 (Crossbowmen, ready it to test) must NOT get OneUnit { unit_index: 1 }
    state.players[1].units[0].state = UnitState::Ready;
    activate_unit_ability(
        &mut state,
        &mut undo,
        1,
        CROSSBOWMEN_P1_ID,
        CROSSBOWMEN_RANGED_ABILITY,
    );
    assert_eq!(
        state.players[1].combat_accumulator.attack.ranged, 4,
        "OneUnit {{ unit_index: 1 }} must NOT boost unit_index 0 (adds base 2 -> total 4)"
    );

    // 3. Non-combat Move / Influence abilities are unaffected even when UnitAttackBonus is active
    state.combat = None;
    state.players[1].units[1].state = UnitState::Ready;
    state.players[1].move_points = 0;
    state.players[1].influence_points = 0;
    activate_unit_ability(&mut state, &mut undo, 1, PEASANTS_P1_ID, PEASANTS_MOVE_ABILITY);
    assert_eq!(state.players[1].move_points, 2);
    state.players[1].units[1].state = UnitState::Ready;
    activate_unit_ability(&mut state, &mut undo, 1, PEASANTS_P1_ID, PEASANTS_INFLUENCE_ABILITY);
    assert_eq!(state.players[1].influence_points, 2);
}

#[test]
fn coordinated_fire_bonus_expires_on_combat_end_and_undo() {
    const SHOCKTROOPS_ID: &str = "unit_st";
    const CROSSBOWMEN_ID: &str = "unit_xb";
    const COORDINATED_FIRE_ABILITY: usize = 0;
    const CROSSBOWMEN_RANGED_ABILITY: usize = 2;

    // Case 1: Undo removes UnitAttackBonus and subsequent unit attack gets base value
    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, SHOCKTROOPS_ID, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_UTEM_CROSSBOWMEN, CROSSBOWMEN_ID));

    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_ID, COORDINATED_FIRE_ABILITY);
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::UnitAttackBonus { .. }
        )
    }));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let undo_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Undo))
        .expect("Undo should be legal after Coordinated Fire")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &undo_action, legal.epoch).unwrap();

    assert!(
        state.active_modifiers.iter().all(|m| {
            !matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::UnitAttackBonus { .. }
            )
        }),
        "Undo must remove UnitAttackBonus modifier"
    );
    activate_unit_ability(
        &mut state,
        &mut undo,
        0,
        CROSSBOWMEN_ID,
        CROSSBOWMEN_RANGED_ABILITY,
    );
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged, 2,
        "Crossbowmen should get base 2 ranged after Coordinated Fire is undone"
    );

    // Case 2: Combat end expires UnitAttackBonus; a second combat gets base value only
    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, SHOCKTROOPS_ID, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_UTEM_CROSSBOWMEN, CROSSBOWMEN_ID));

    activate_unit_ability(&mut state, &mut undo, 0, SHOCKTROOPS_ID, COORDINATED_FIRE_ABILITY);
    // Complete combat by advancing phases and assigning unblocked damage to hero
    advance_combat_to_completion(&mut state, &mut undo, 0, true);
    assert!(
        state.active_modifiers.iter().all(|m| {
            !matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::UnitAttackBonus { .. }
            )
        }),
        "Combat end must expire UnitAttackBonus modifier"
    );

    // Enter a fresh combat; Crossbowmen must only get base 2 ranged
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    activate_unit_ability(
        &mut state,
        &mut undo,
        0,
        CROSSBOWMEN_ID,
        CROSSBOWMEN_RANGED_ABILITY,
    );
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged, 2,
        "Second combat must not inherit expired UnitAttackBonus"
    );
}

#[test]
fn sorcerers_strip_fort_adds_nullifier_and_ranged() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_SORCERERS, "unit_sorc", &[ENEMY_DIGGERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    // Give white mana for strip_fort (ability_index 1, costs white)
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_sorc"
    )).expect("strip fort should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have AbilityNullifier(Fortified) modifier
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AbilityNullifier { ability: Some(EnemyAbilityType::Fortified), .. }
    )));
    // Should add ranged 3 bound to the targeted enemy (not global accumulator)
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
    let combat = state.combat.as_ref().unwrap();
    let bonus = combat.per_enemy_attack.get("enemy_0").unwrap();
    assert_eq!(bonus.ranged, 3);
    assert_eq!(bonus.ranged_elements.physical, 3);
}

#[test]
fn sorcerers_strip_resist_adds_remove_resistances_and_ranged() {
    // Use orc_war_beasts (Fire+Ice resist) to verify resistances removed
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_SORCERERS, "unit_sorc", &[ENEMY_ORC_WAR_BEASTS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    // Give green mana for strip_resist (ability_index 2, costs green)
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_sorc"
    )).expect("strip resist should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have RemoveResistances modifier
    assert!(state.active_modifiers.iter().any(|m|
        matches!(m.effect, mk_types::modifier::ModifierEffect::RemoveResistances)
    ));
    // Should add ranged 3 bound to the targeted enemy (not global accumulator)
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
    let combat = state.combat.as_ref().unwrap();
    let bonus = combat.per_enemy_attack.get("enemy_0").unwrap();
    assert_eq!(bonus.ranged, 3);
    assert_eq!(bonus.ranged_elements.physical, 3);
}

#[test]
fn amotep_freezers_freeze_applies_skip_attack_and_armor_reduction() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_AMOTEP_FREEZERS, "unit_af", &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    // Give blue mana for freeze (ability_index 2, costs blue)
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Blue,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_af"
    )).expect("freeze should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have EnemySkipAttack + armor -3
    assert!(state.active_modifiers.iter().any(|m|
        matches!(m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
    ));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat: mk_types::modifier::EnemyStat::Armor, amount: -3, .. }
    )));
}

#[test]
fn amotep_freezers_excludes_ice_resistant() {
    // Crystal sprites have Ice resistance — the only enemy is filtered out, so
    // freeze is not offered.
    let (mut state, undo) = setup_select_enemy_combat(UNIT_AMOTEP_FREEZERS, "unit_af", &[ENEMY_CRYSTAL_SPRITES]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Blue,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_af"
    ));
    assert!(action.is_none(), "freeze must not be offered against only ice-resistant enemies");
}

#[test]
fn delphana_masters_destroy_if_blocked() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_DELPHANA_MASTERS, "unit_dm", &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    // Give red mana for destroy_if_blocked (ability_index 1, costs red)
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_dm"
    )).expect("destroy if blocked should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    assert!(state.active_modifiers.iter().any(|m|
        matches!(m.effect, mk_types::modifier::ModifierEffect::DefeatIfBlocked)
    ));
}

#[test]
fn delphana_masters_strip_defenses() {
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_DELPHANA_MASTERS, "unit_dm", &[ENEMY_DIGGERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    // Give white mana for strip_defenses (ability_index 3, costs white)
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 3, .. }
        if unit_instance_id.as_str() == "unit_dm"
    )).expect("strip defenses should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have both AbilityNullifier(Fortified) and RemoveResistances
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AbilityNullifier { ability: Some(EnemyAbilityType::Fortified), .. }
    )));
    assert!(state.active_modifiers.iter().any(|m|
        matches!(m.effect, mk_types::modifier::ModifierEffect::RemoveResistances)
    ));
}

#[test]
fn delphana_masters_white_enables_blue_cancel_against_crystal_sprites() {
    const UNIT_DM_WHITE: &str = "unit_dm_white";
    const UNIT_DM_BLUE: &str = "unit_dm_blue";
    const DELPHANA_CANCEL_ABILITY: usize = 0;
    const DELPHANA_STRIP_DEFENSES_ABILITY: usize = 3;

    let (mut state, mut undo) = setup_select_enemy_combat(
        mk_data::units::UNIT_DELPHANA_MASTERS,
        UNIT_DM_WHITE,
        &[ENEMY_CRYSTAL_SPRITES],
    );
    state
        .players[0]
        .units
        .push(make_ready_unit(mk_data::units::UNIT_DELPHANA_MASTERS, UNIT_DM_BLUE));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_mana_token(&mut state, 0, ManaColor::White);
    push_mana_token(&mut state, 0, ManaColor::Blue);

    // Before white strip defenses, Crystal Sprites' Ice resistance blocks blue cancel.
    let legal_before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_before.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index }
            if unit_instance_id.as_str() == UNIT_DM_BLUE
                && *ability_index == DELPHANA_CANCEL_ABILITY
        )),
        "blue cancel must not be offered before Crystal Sprites' Ice resistance is removed"
    );

    // White strip defenses pushes RemoveResistances on Crystal Sprites.
    activate_unit_ability(
        &mut state,
        &mut undo,
        0,
        UNIT_DM_WHITE,
        DELPHANA_STRIP_DEFENSES_ABILITY,
    );
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(m.effect, mk_types::modifier::ModifierEffect::RemoveResistances)
    }));

    // After white strip defenses, blue cancel must now be offered and resolve.
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let cancel_action = legal_after
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index }
            if unit_instance_id.as_str() == UNIT_DM_BLUE
                && *ability_index == DELPHANA_CANCEL_ABILITY
        ))
        .expect("blue cancel should be offered after RemoveResistances strips Ice resistance")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &cancel_action, legal_after.epoch).unwrap();

    assert!(state.active_modifiers.iter().any(|m| {
        matches!(m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
    }));
    let combat = state.combat.as_ref().unwrap();
    let player_id = &state.players[0].id;
    assert_eq!(
        crate::combat_resolution::unassigned_attacks(combat, player_id, &state.active_modifiers)
            .count(),
        0,
        "Crystal Sprites' attacks should be skipped after blue cancel resolves"
    );
}

#[test]
fn amotep_freezers_freeze_targets_ice_resistant_enemy_after_resistance_removal() {
    const UNIT_AF_ID: &str = "unit_af";
    const ENEMY_0: &str = "enemy_0";
    const FREEZE_ABILITY: usize = 2;

    let (mut state, mut undo) = setup_select_enemy_combat(
        UNIT_AMOTEP_FREEZERS,
        UNIT_AF_ID,
        &[ENEMY_ICE_MAGES],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].hand = vec![CardId::from(CARD_EXPOSE)];
    push_mana_token(&mut state, 0, ManaColor::White);
    push_mana_token(&mut state, 0, ManaColor::Blue);

    // Before Expose, Freeze must not be offered against Ice-resistant Ice Mages.
    let legal_before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_before.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index }
            if unit_instance_id.as_str() == UNIT_AF_ID && *ability_index == FREEZE_ABILITY
        )),
        "Freeze must not be offered before Ice resistance is removed"
    );

    // Play Expose basic to strip Ice Mages' resistances.
    let expose_action = legal_before
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_EXPOSE))
        .expect("Expose basic should be playable")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &expose_action, legal_before.epoch).unwrap();

    // After Expose removes Ice resistance, Freeze is offered and resolves against Ice Mages.
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let freeze_action = legal_after
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index }
            if unit_instance_id.as_str() == UNIT_AF_ID && *ability_index == FREEZE_ABILITY
        ))
        .expect("Freeze should be offered once Ice resistance is removed")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &freeze_action, legal_after.epoch).unwrap();

    assert!(state.active_modifiers.iter().any(|m| {
        matches!(m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
    }));
    let combat = state.combat.as_ref().unwrap();
    let enemy = &combat.enemies[0];
    let def = mk_data::enemies::get_enemy(ENEMY_ICE_MAGES).unwrap();
    let armor = crate::combat_resolution::effective_enemy_armor(
        combat,
        enemy,
        def,
        &state.active_modifiers,
        &state.players[0].id,
        0,
    );
    assert_eq!(armor, 3, "Ice Mages armor should drop from 6 to 3 after Freeze");
    assert_eq!(
        crate::combat_resolution::unassigned_attacks(
            combat,
            &state.players[0].id,
            &state.active_modifiers,
        )
        .count(),
        0,
        "Ice Mages' attack should be skipped after Freeze"
    );
    assert_eq!(enemy.instance_id.as_str(), ENEMY_0);
}

#[test]
fn arcane_immune_enemy_keeps_resistance_after_strip_defenses() {
    const UNIT_DM_WHITE: &str = "unit_dm_white";
    const UNIT_DM_RED: &str = "unit_dm_red";
    const DELPHANA_DESTROY_IF_BLOCKED_ABILITY: usize = 1;
    const DELPHANA_STRIP_DEFENSES_ABILITY: usize = 3;

    // Blood Demon has Fire resistance AND ArcaneImmunity.
    let (mut state, mut undo) = setup_select_enemy_combat(
        mk_data::units::UNIT_DELPHANA_MASTERS,
        UNIT_DM_WHITE,
        &[ENEMY_BLOOD_DEMON],
    );
    state
        .players[0]
        .units
        .push(make_ready_unit(mk_data::units::UNIT_DELPHANA_MASTERS, UNIT_DM_RED));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_mana_token(&mut state, 0, ManaColor::White);
    push_mana_token(&mut state, 0, ManaColor::Red);

    // Strip Defenses can target Blood Demon, but ArcaneImmunity blocks RemoveResistances.
    activate_unit_ability(
        &mut state,
        &mut undo,
        0,
        UNIT_DM_WHITE,
        DELPHANA_STRIP_DEFENSES_ABILITY,
    );
    assert!(
        !state.active_modifiers.iter().any(|m| {
            matches!(m.effect, mk_types::modifier::ModifierEffect::RemoveResistances)
        }),
        "ArcaneImmunity must block RemoveResistances from Strip Defenses"
    );

    let player_id = &state.players[0].id;
    let blood_demon = &state.combat.as_ref().unwrap().enemies[0];
    assert!(
        crate::combat_resolution::enemy_has_resistance(
            &state.active_modifiers,
            blood_demon,
            ResistanceElement::Fire,
            Some(player_id),
        ),
        "Arcane Immune Blood Demon must retain Fire resistance"
    );

    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_after.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index }
            if unit_instance_id.as_str() == UNIT_DM_RED
                && *ability_index == DELPHANA_DESTROY_IF_BLOCKED_ABILITY
        )),
        "Red destroy-if-blocked must remain unavailable against Arcane Immune Fire-resistant Blood Demon"
    );
}

#[test]
fn arcane_immunity_blocks_skip_attack() {
    // Shadow has ArcaneImmunity. Weaken template: armor_change blocked by AI, attack_change not.
    // Use shocktroops weaken (no AI exclusion filter) against shadow.
    let (mut state2, mut undo2) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_SHADOW]);
    state2.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state2, 0, &undo2);
    // Weaken (index 1) has skip_attack=false, so this tests armor_change blocked by AI.
    // Let's actually use delphana cancel (index 0) which has skip_attack + exclude_arcane_immune=true + exclude_resistance=Some(Ice).
    // For a clean AI test, use a non-filtering template that has effects blocked by AI.
    // Weaken template: armor_change=-1 (blocked by AI), attack_change=-1 (NOT blocked by AI)
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_st"
    )).expect("weaken should be available against shadow");

    let _ = apply_legal_action(&mut state2, &mut undo2, 0, action, legal.epoch);

    // armor_change is blocked by AI → no armor modifier
    let has_armor_mod = state2.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat: mk_types::modifier::EnemyStat::Armor, .. }
    ));
    assert!(!has_armor_mod, "armor modifier should be blocked by ArcaneImmunity");

    // attack_change is NOT blocked by AI → should have attack modifier
    let has_attack_mod = state2.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat: mk_types::modifier::EnemyStat::Attack, amount: -1, .. }
    ));
    assert!(has_attack_mod, "attack modifier should bypass ArcaneImmunity");
}

#[test]
fn arcane_immunity_does_not_block_damage_redirect() {
    // Taunt has damage_redirect_from_unit=true — should bypass AI
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Taunt = ability_index 2
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_st"
    )).expect("taunt should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // damage_redirect should still be set (bypasses AI)
    let combat = state.combat.as_ref().unwrap();
    assert!(combat.damage_redirects.contains_key("enemy_0"), "damage redirect should bypass AI");

    // attack_change should also bypass AI
    let has_attack_mod = state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat: mk_types::modifier::EnemyStat::Attack, amount: -3, .. }
    ));
    assert!(has_attack_mod, "attack reduction should bypass AI");
}

#[test]
fn arcane_immunity_does_not_block_bundled_ranged() {
    // Sorcerer strip_fort against AI enemy: nullify_fortified blocked, but bundled_ranged should apply
    let (mut state, mut undo) = setup_select_enemy_combat(UNIT_SORCERERS, "unit_sorc", &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_sorc"
    )).expect("strip fort should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // nullify_fortified should be BLOCKED by AI
    let has_nullifier = state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AbilityNullifier { .. }
    ));
    assert!(!has_nullifier, "AbilityNullifier should be blocked by ArcaneImmunity");

    // bundled_ranged should still apply (bypasses AI), bound to the targeted enemy
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
    let combat = state.combat.as_ref().unwrap();
    let bonus = combat.per_enemy_attack.get("enemy_0").unwrap();
    assert_eq!(bonus.ranged, 3, "bundled ranged should bypass AI");
}

#[test]
fn select_combat_enemy_all_phases_allowed() {
    // SelectCombatEnemy abilities should be available in all combat phases
    let (mut state, undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_PROWLERS]);

    for phase in &[CombatPhase::RangedSiege, CombatPhase::Block, CombatPhase::Attack] {
        state.combat.as_mut().unwrap().phase = *phase;
        state.players[0].units[0].state = UnitState::Ready;

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        // Weaken (index 1) should be available in all combat phases
        let action = legal.actions.iter().find(|a| matches!(a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
            if unit_instance_id.as_str() == "unit_st"
        ));
        assert!(action.is_some(), "SelectCombatEnemy should be available in {:?}", phase);
    }
}

#[test]
fn select_combat_enemy_not_outside_combat() {
    // SelectCombatEnemy should NOT be available outside combat
    let (state, undo) = setup_complex_unit(UNIT_SHOCKTROOPS, "unit_st");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Weaken (index 1) should NOT be available outside combat
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_st"
    ));
    assert!(action.is_none(), "SelectCombatEnemy should NOT be available outside combat");
}

#[test]
fn contract_test_select_combat_enemy_abilities() {
    // Ensure all new SelectCombatEnemy and CoordinatedFire abilities are executable
    let (mut state, undo) = setup_select_enemy_combat(UNIT_SHOCKTROOPS, "unit_st", &[ENEMY_PROWLERS, ENEMY_ORC_TRACKER]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    assert_all_executable(&state, &undo, 0);
}

#[test]
fn contract_test_delphana_masters_all_abilities() {
    let (mut state, undo) = setup_select_enemy_combat(UNIT_DELPHANA_MASTERS, "unit_dm", &[ENEMY_PROWLERS, ENEMY_ORC_TRACKER]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    // Give mana for all 4 abilities (blue, red, green, white)
    for color in [ManaColor::Blue, ManaColor::Red, ManaColor::Green, ManaColor::White] {
        state.players[0].pure_mana.push(mk_types::state::ManaToken {
            color,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }
    assert_all_executable(&state, &undo, 0);
}

// =========================================================================
// Foresters: MoveWithTerrainReduction
// =========================================================================

#[test]
fn foresters_activation_grants_move_and_terrain_modifiers() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_FORESTERS, "unit_for");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Foresters ability index 1 = MoveWithTerrainReduction
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_for"
    )).expect("MoveWithTerrainReduction should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Check move points gained
    assert_eq!(state.players[0].move_points, 2);

    // Check 3 terrain cost modifiers were pushed
    use mk_types::modifier::{ModifierEffect, TerrainOrAll, ModifierDuration, ModifierScope};
    let terrain_mods: Vec<_> = state.active_modifiers.iter().filter(|m| {
        matches!(&m.effect, ModifierEffect::TerrainCost { .. })
    }).collect();
    assert_eq!(terrain_mods.len(), 3);

    // Verify each modifier is Turn duration and SelfScope
    for m in &terrain_mods {
        assert_eq!(m.duration, ModifierDuration::Turn);
        assert!(matches!(&m.scope, ModifierScope::SelfScope));
    }

    // Check specific terrains are covered
    let has_forest = terrain_mods.iter().any(|m| matches!(&m.effect,
        ModifierEffect::TerrainCost { terrain: TerrainOrAll::Specific(Terrain::Forest), amount: -1, minimum: 0, .. }
    ));
    let has_hills = terrain_mods.iter().any(|m| matches!(&m.effect,
        ModifierEffect::TerrainCost { terrain: TerrainOrAll::Specific(Terrain::Hills), amount: -1, minimum: 0, .. }
    ));
    let has_swamp = terrain_mods.iter().any(|m| matches!(&m.effect,
        ModifierEffect::TerrainCost { terrain: TerrainOrAll::Specific(Terrain::Swamp), amount: -1, minimum: 0, .. }
    ));
    assert!(has_forest, "Missing forest terrain modifier");
    assert!(has_hills, "Missing hills terrain modifier");
    assert!(has_swamp, "Missing swamp terrain modifier");
}

#[test]
fn foresters_terrain_cost_forest_reduced() {
    use crate::movement::get_terrain_cost;
    use mk_types::modifier::*;

    const MOD_FOREST: &str = "test_1";

    // Forest day cost = 3, with Foresters -1 = 2
    let base = get_terrain_cost(Terrain::Forest, TimeOfDay::Day).unwrap();
    assert_eq!(base, 3);

    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].move_points = 10;

    let pid = state.players[0].id.clone();
    state.active_modifiers = vec![ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_FOREST),
        effect: ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::Specific(Terrain::Forest),
            amount: -1,
            minimum: 0,
            replace_cost: None,
            coordinate: None,
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        source: ModifierSource::Unit { unit_index: 0, player_id: pid.clone() },
        created_at_round: 0,
        created_by_player_id: pid,
    }];

    let forest_coord = state
        .map
        .hexes
        .values()
        .find(|h| h.terrain == Terrain::Forest)
        .expect("Starting tile should contain a Forest hex")
        .coord;
    let result = crate::movement::evaluate_move_entry(&state, 0, forest_coord);
    assert_eq!(result.cost, Some(2), "Forest cost should be reduced from 3 to 2");
}

#[test]
fn foresters_terrain_cost_desert_unchanged() {
    // Desert should NOT be affected by Foresters (only forest/hills/swamp)
    use mk_types::modifier::*;

    const MOD_FOREST: &str = "test_1";
    const MOD_HILLS: &str = "test_2";
    const MOD_SWAMP: &str = "test_3";

    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].move_points = 10;

    let pid = state.players[0].id.clone();
    state.active_modifiers = vec![
        ActiveModifier {
            id: mk_types::ids::ModifierId::from(MOD_FOREST),
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Forest),
                amount: -1, minimum: 0, replace_cost: None, coordinate: None,
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            source: ModifierSource::Unit { unit_index: 0, player_id: pid.clone() },
            created_at_round: 0,
            created_by_player_id: pid.clone(),
        },
        ActiveModifier {
            id: mk_types::ids::ModifierId::from(MOD_HILLS),
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Hills),
                amount: -1, minimum: 0, replace_cost: None, coordinate: None,
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            source: ModifierSource::Unit { unit_index: 0, player_id: pid.clone() },
            created_at_round: 0,
            created_by_player_id: pid.clone(),
        },
        ActiveModifier {
            id: mk_types::ids::ModifierId::from(MOD_SWAMP),
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Swamp),
                amount: -1, minimum: 0, replace_cost: None, coordinate: None,
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            source: ModifierSource::Unit { unit_index: 0, player_id: pid.clone() },
            created_at_round: 0,
            created_by_player_id: pid,
        },
    ];

    // Confirm Foresters modifiers actually match this player before asserting Desert is unaffected.
    let forest_coord = state
        .map
        .hexes
        .values()
        .find(|h| h.terrain == Terrain::Forest)
        .expect("Starting tile should contain a Forest hex")
        .coord;
    assert_eq!(
        crate::movement::evaluate_move_entry(&state, 0, forest_coord).cost,
        Some(2),
        "Foresters modifier should reduce Forest day cost from 3 to 2"
    );

    // Starting tile A has no Desert hex, so insert one explicitly.
    let desert_coord = HexCoord::new(5, 0);
    state.map.hexes.insert(
        desert_coord.key(),
        mk_types::state::HexState {
            coord: desert_coord,
            terrain: Terrain::Desert,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );

    // Desert day cost = 5, night cost = 3; neither should be affected by Foresters.
    assert_eq!(
        crate::movement::evaluate_move_entry(&state, 0, desert_coord).cost,
        Some(5),
        "Desert day cost should NOT be affected by Foresters"
    );
    state.time_of_day = TimeOfDay::Night;
    assert_eq!(
        crate::movement::evaluate_move_entry(&state, 0, desert_coord).cost,
        Some(3),
        "Desert night cost should NOT be affected by Foresters"
    );
}

// =========================================================================
// Unit damage assignment
// =========================================================================

#[test]
fn assign_damage_to_hero_available_in_assign_damage_phase() {
    let (state, undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let hero_action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 0 }
    ));
    assert!(hero_action.is_some(), "AssignDamageToHero should be available");
}

#[test]
fn assign_damage_to_unit_available_when_units_present() {
    let (state, undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let unit_action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, .. }
    ));
    assert!(unit_action.is_some(), "AssignDamageToUnit should be available");
}

#[test]
fn assign_damage_no_unit_options_when_units_not_allowed() {
    let (mut state, undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);
    // Dungeons: units_allowed = false
    state.combat.as_mut().unwrap().units_allowed = false;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let unit_action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToUnit { .. }
    ));
    assert!(unit_action.is_none(), "No unit options when units_allowed=false");
    // Hero option should still exist
    let hero_action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToHero { .. }
    ));
    assert!(hero_action.is_some(), "AssignDamageToHero should still be available");
}

#[test]
fn assign_damage_sequential_only_first_attack() {
    // Two enemies — only the first unassigned attack should be enumerated
    let (state, undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS, ENEMY_DIGGERS]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Should only have enemy_index=0 actions (prowlers first)
    let prowler_hero = legal.actions.iter().any(|a| matches!(a,
        LegalAction::AssignDamageToHero { enemy_index: 0, .. }
    ));
    let diggers_hero = legal.actions.iter().any(|a| matches!(a,
        LegalAction::AssignDamageToHero { enemy_index: 1, .. }
    ));
    assert!(prowler_hero, "First enemy should be available");
    assert!(!diggers_hero, "Second enemy should NOT be available yet");
}

#[test]
fn end_combat_phase_only_when_all_assigned() {
    let (mut state, undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);

    // Not all assigned yet
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_phase = legal.actions.iter().any(|a| matches!(a, LegalAction::EndCombatPhase));
    assert!(!end_phase, "EndCombatPhase should NOT be available when damage not all assigned");

    // Mark the single attack as assigned
    state.combat.as_mut().unwrap().enemies[0].attacks_damage_assigned[0] = true;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_phase = legal.actions.iter().any(|a| matches!(a, LegalAction::EndCombatPhase));
    assert!(end_phase, "EndCombatPhase should be available when all damage assigned");
}

#[test]
fn assign_damage_to_hero_adds_wound_cards() {
    // Prowlers: 4 physical attack. Hero armor is 2 (Arythea level 1). Wounds = ceil((4-2)/1) = 2
    let (mut state, mut undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);
    let initial_hand_len = state.players[0].hand.len();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 0 }
    )).unwrap();

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Wound cards should have been added to hand
    let wound_count = state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
    assert!(wound_count > 0, "Hero should have received wound cards");
    assert!(state.players[0].hand.len() > initial_hand_len, "Hand should be larger after taking wounds");
}

#[test]
fn assign_damage_poison_gives_unit_two_wounds() {
    // Mummy: 4 physical attack, Poison.
    // Peasants: level 1, armor 3 (4 > 3 → wounded).
    // Official rulebook §6a: Poison gives the unit 2 Wound cards instead of 1 (NOT destruction).
    let (mut state, mut undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_MUMMY]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, .. }
    )).unwrap();

    assert_eq!(state.players[0].units.len(), 1);
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].units.len(), 1, "Poison should wound twice, not destroy unit");
    assert!(state.players[0].units[0].wounded, "Unit should be wounded");
    assert!(state.players[0].units[0].poisoned, "Unit should be poisoned");
    assert_eq!(state.players[0].units[0].wound_count(), 2, "Poisoned unit should have 2 wounds");
}

#[test]
fn assign_damage_unit_absorbs_within_armor() {
    // Altem Guardians: level 4, armor 7, no printed resistance. Diggers: 3 Physical attack.
    // Per rulebook: non-resistant unit is wounded on any damage > 0, absorbing all 3 with 0 leftover.
    let (mut state, mut undo) = setup_damage_assignment_combat(UNIT_ALTEM_GUARDIANS, "unit_ag", &[ENEMY_DIGGERS]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, .. }
    )).unwrap();

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch).unwrap();
    assert_eq!(state.players[0].units.len(), 1, "Unit should survive");
    assert!(state.players[0].units[0].wounded, "Non-resistant unit must be wounded on any assigned damage > 0");
    assert!(
        state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "3 damage absorbed by Armor 7 leaves 0 leftover"
    );
}

#[test]
fn assign_damage_unit_wounded_when_damage_exceeds_armor() {
    // Prowlers: 4 physical attack. Peasants: level 1, armor 3.
    // 4 > 3 → unit wounded (first wound).
    let (mut state, mut undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, .. }
    )).unwrap();

    assert!(!state.players[0].units[0].wounded);
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].units.len(), 1, "Unit should survive first wound");
    assert!(state.players[0].units[0].wounded, "Unit should be wounded");
}

#[test]
fn assign_damage_wounded_unit_not_eligible() {
    // Rules: "You can assign damage to a Unit as long as it is not Wounded."
    // Pre-wound the unit → AssignDamageToUnit should NOT be offered.
    let (mut state, _undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);
    state.players[0].units[0].wounded = true;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &_undo);
    let has_unit_assign = legal.actions.iter().any(|a| matches!(a,
        LegalAction::AssignDamageToUnit { .. }
    ));
    assert!(!has_unit_assign, "Wounded unit should not be eligible for damage assignment");

    // Only AssignDamageToHero should be available
    let has_hero_assign = legal.actions.iter().any(|a| matches!(a,
        LegalAction::AssignDamageToHero { .. }
    ));
    assert!(has_hero_assign, "AssignDamageToHero should still be available");
}

#[test]
fn assign_damage_paralyze_destroys_unit() {
    // Medusa: 6 physical attack, Paralyze. Unit should be instantly destroyed.
    let (mut state, mut undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_MEDUSA]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, .. }
    )).unwrap();

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
    assert_eq!(state.players[0].units.len(), 0, "Paralyze should destroy unit");
}

#[test]
fn no_units_auto_assigns_all_to_hero() {
    // When no units: Block→AssignDamage should auto-assign and allow EndCombatPhase
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[0].units.clear(); // No units

    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default()).unwrap();

    // Go directly to Block phase and end it (no blocks)
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_phase = legal.actions.iter().find(|a| matches!(a, LegalAction::EndCombatPhase)).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, end_phase, legal.epoch);

    // Should now be in AssignDamage phase, but auto-assigned since no units
    // EndCombatPhase should be available (all auto-assigned)
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::AssignDamage);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_phase = legal.actions.iter().any(|a| matches!(a, LegalAction::EndCombatPhase));
    assert!(end_phase, "EndCombatPhase should be available after auto-assign");
    // No interactive assignment actions should be present
    let assign_hero = legal.actions.iter().any(|a| matches!(a, LegalAction::AssignDamageToHero { .. }));
    assert!(!assign_hero, "No interactive assignment when auto-assigned");
}

#[test]
fn all_enemies_blocked_skips_interactive_assignment() {
    // When all enemy attacks are blocked, AssignDamage has nothing to assign
    let (mut state, undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_PROWLERS]);
    // Mark all attacks as blocked
    state.combat.as_mut().unwrap().enemies[0].attacks_blocked[0] = true;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Only EndCombatPhase should be available (no unblocked attacks)
    let end_phase = legal.actions.iter().any(|a| matches!(a, LegalAction::EndCombatPhase));
    assert!(end_phase, "EndCombatPhase should be available when all blocked");
    let assign_hero = legal.actions.iter().any(|a| matches!(a, LegalAction::AssignDamageToHero { .. }));
    assert!(!assign_hero, "No assignment needed when all attacks blocked");
}

#[test]
fn assign_damage_paralyze_to_hero_discards_hand() {
    // Medusa: Paralyze. After AssignDamage phase ends, non-wound cards discarded from hand.
    let (mut state, mut undo) = setup_damage_assignment_combat(UNIT_PEASANTS, "unit_p", &[ENEMY_MEDUSA]);
    // Remove unit so damage goes to hero
    state.players[0].units.clear();
    // Re-enter combat to get clean state
    state.combat = None;
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default()).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    // Make sure hand has non-wound cards
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE), CardId::from(CARD_WOUND)];

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 0 }
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Now end the AssignDamage phase → paralyze discards non-wound cards
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_phase = legal.actions.iter().find(|a| matches!(a, LegalAction::EndCombatPhase)).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, end_phase, legal.epoch);

    // All non-wound cards should be in discard, only wounds remain in hand
    let non_wounds_in_hand = state.players[0].hand.iter().filter(|c| c.as_str() != CARD_WOUND).count();
    assert_eq!(non_wounds_in_hand, 0, "Paralyze should discard all non-wound cards from hand");
}

// =========================================================================
// Altem Mages abilities
// =========================================================================

// --- Ability 1: GainManaChoose ---

#[test]
fn altem_mages_gain_mana_enumerated_outside_combat() {
    let (state, undo) = setup_complex_unit(UNIT_ALTEM_MAGES, "unit_am");
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
        if unit_instance_id.as_str() == "unit_am"
    ));
    assert!(action.is_some(), "GainManaChoose should be available outside combat");
}

#[test]
fn altem_mages_gain_mana_not_in_combat() {
    let (state, undo) = setup_altem_mages_combat(CombatPhase::Attack);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
        if unit_instance_id.as_str() == "unit_am"
    ));
    assert!(action.is_none(), "GainManaChoose should NOT be available in combat");
}

#[test]
fn altem_mages_gain_mana_creates_pending_with_remaining() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_ALTEM_MAGES, "unit_am");
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have 4-option choice with remaining_choices=1
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, remaining_choices: 1, .. })
        if options.len() == 4
    ));
}

#[test]
fn altem_mages_gain_mana_two_sequential_choices() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_ALTEM_MAGES, "unit_am");
    state.players[0].pure_mana.clear();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // First choice: pick Red (index 0)
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    // Should have a red token and another pending with remaining=0
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { remaining_choices: 0, .. })
    ));

    // Second choice: pick Blue (index 1)
    let legal3 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve2 = legal3.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve2, legal3.epoch);

    // Should have two tokens and no more pending
    assert_eq!(state.players[0].pure_mana.len(), 2);
    assert_eq!(state.players[0].pure_mana[1].color, ManaColor::Blue);
    assert!(!state.players[0].pending.has_active());
}

// --- Ability 2: AltemMagesColdFire ---

#[test]
fn altem_mages_coldfire_enumerated_in_block_and_attack_only() {
    for (phase, expected) in [
        (CombatPhase::RangedSiege, false),
        (CombatPhase::Block, true),
        (CombatPhase::Attack, true),
    ] {
        let (state, undo) = setup_altem_mages_combat(phase);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let available = legal.actions.iter().any(|a| matches!(a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
            if unit_instance_id.as_str() == "unit_am"
        ));
        assert_eq!(available, expected, "ColdFire availability mismatch in {:?}", phase);
    }
}

#[test]
fn altem_mages_coldfire_base_options_no_mana() {
    use mk_types::pending::UnitAbilityChoiceOption;
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();
    state.source.dice.clear();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Only 2 free options: Attack 5 and Block 5
    if let Some(ActivePending::UnitAbilityChoice { ref options, .. }) = state.players[0].pending.active {
        assert_eq!(options.len(), 2, "Should have 2 base options; got {:?}", options);
        assert!(matches!(options[0], UnitAbilityChoiceOption::GainColdFireAttack { value: 5, .. }));
        assert!(matches!(options[1], UnitAbilityChoiceOption::GainColdFireBlock { value: 5, .. }));
    } else {
        panic!("Expected UnitAbilityChoice pending");
    }
}

#[test]
fn altem_mages_coldfire_with_blue_mana() {
    use mk_types::pending::UnitAbilityChoiceOption;
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();
    state.source.dice.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Blue,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // 2 free + 2 blue = 4 options
    if let Some(ActivePending::UnitAbilityChoice { ref options, .. }) = state.players[0].pending.active {
        assert_eq!(options.len(), 4, "Should have 4 options with blue; got {:?}", options);
        assert!(options.iter().any(|o| matches!(o, UnitAbilityChoiceOption::GainColdFireAttack { value: 7, .. })));
    } else {
        panic!("Expected UnitAbilityChoice pending");
    }
}

#[test]
fn altem_mages_coldfire_with_both_mana() {
    use mk_types::pending::{UnitAbilityChoiceOption, AltemMagesManaScaling};
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();
    // Give both blue and red mana
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Blue,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // 2 free + 2 blue + 2 red + 2 both = 8 options
    if let Some(ActivePending::UnitAbilityChoice { ref options, .. }) = state.players[0].pending.active {
        assert_eq!(options.len(), 8, "Should have 8 options with both; got {:?}", options);
        assert!(options.iter().any(|o| matches!(o,
            UnitAbilityChoiceOption::GainColdFireAttack { value: 9, mana_cost: AltemMagesManaScaling::Both }
        )));
    } else {
        panic!("Expected UnitAbilityChoice pending");
    }
}

#[test]
fn altem_mages_coldfire_free_attack() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Choose Attack 5 (index 0)
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 5);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn altem_mages_coldfire_free_block() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Block);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Choose Block 5 (index 1)
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    assert_eq!(state.players[0].combat_accumulator.block, 5);
    assert_eq!(state.players[0].combat_accumulator.block_elements.cold_fire, 5);
}

#[test]
fn altem_mages_coldfire_blue_attack_consumes_mana() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = mk_types::state::Crystals::default();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Blue,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Choose Blue Attack 7 (index 2)
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 2 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7);
    // Blue mana should be consumed
    assert!(state.players[0].pure_mana.is_empty(), "Blue mana should be consumed");
}

// --- Ability 3: AltemMagesAttackModifier ---

#[test]
fn altem_mages_attack_modifier_not_enumerated_without_black_mana() {
    let (mut state, undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].pure_mana.clear();
    state.source.dice.clear();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    ));
    assert!(action.is_none(), "AttackModifier should NOT be available without black mana");

    // Positive control: adding a Black token enables the modifier at Night.
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });
    let legal_with_black = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action_with_black = legal_with_black.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    ));
    assert!(action_with_black.is_some(), "AttackModifier should be available at Night with black mana");
}

#[test]
fn altem_mages_attack_modifier_enumerated_with_black_mana() {
    let (mut state, undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    ));
    assert!(action.is_some(), "AttackModifier should be available with black mana");
}

#[test]
fn altem_mages_attack_modifier_consumes_black_mana() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Black mana should be consumed
    assert!(state.players[0].pure_mana.is_empty(), "Black mana consumed");
    // Should have 2-option choice
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, .. }) if options.len() == 2
    ));
}

#[test]
fn altem_mages_coldfire_modifier_transforms_attacks() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Choose TransformAttacksToColdFire (index 0)
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    // Modifier should be active
    let has_modifier = state.active_modifiers.iter().any(|m| {
        matches!(m.effect, ModifierEffect::TransformAttacksColdFire)
    });
    assert!(has_modifier, "TransformAttacksColdFire modifier should be active");
}

#[test]
fn altem_mages_siege_modifier_adds_siege() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Choose AddSiegeToAllAttacks (index 1)
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    let has_modifier = state.active_modifiers.iter().any(|m| {
        matches!(m.effect, ModifierEffect::AddSiegeToAttacks)
    });
    assert!(has_modifier, "AddSiegeToAttacks modifier should be active");
}

// --- Modifier integration ---

#[test]
fn coldfire_modifier_transforms_subsequent_card_attack() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    // Activate modifier: choose ColdFire
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    // Now play Rage basic (GainAttack 2 Physical Melee)
    let legal3 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let rage = legal3.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, rage, legal3.epoch);

    // Rage basic is a Choice (Attack 2 OR Block 2) — resolve by choosing Attack (index 0)
    let legal4 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve_rage = legal4.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve_rage, legal4.epoch);

    // Attack should be ColdFire, not Physical
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 2,
        "Rage attack should be transformed to ColdFire");
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 0,
        "No physical attack with ColdFire modifier");
}

#[test]
fn siege_modifier_mirrors_attack_to_siege() {
    let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state.players[0].pure_mana.clear();
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Die,
        cannot_power_spells: false,
    });

    // Activate modifier: choose Siege
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_am"
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal2.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

    // Now play Rage basic (GainAttack 2 Physical Melee)
    let legal3 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let rage = legal3.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, rage, legal3.epoch);

    // Rage basic is a Choice (Attack 2 OR Block 2) — resolve by choosing Attack (index 0)
    let legal4 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve_rage = legal4.actions.iter().find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve_rage, legal4.epoch);

    // Routed directly to siege so AddSiegeToAttacks never double-counts.
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 2,
        "AddSiegeToAttacks should route melee attack directly to siege");
}

// =========================================================================
// Scouts: MoveWithExtendedExplore
// =========================================================================

#[test]
fn scouts_extended_explore_enumerated_outside_combat() {
    let (state, undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_extended_explore = legal.actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_scout"
    ));
    assert!(has_extended_explore, "MoveWithExtendedExplore (index 2) should be available outside combat");
}

#[test]
fn scouts_extended_explore_not_in_combat() {
    let (mut state, undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");
    state.combat = Some(Box::new(CombatState::default()));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_extended_explore = legal.actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_scout"
    ));
    assert!(!has_extended_explore, "MoveWithExtendedExplore should NOT be available in combat");
}

#[test]
fn scouts_extended_explore_grants_move_and_modifier() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 2, .. }
        if unit_instance_id.as_str() == "unit_scout"
    )).expect("MoveWithExtendedExplore should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    assert_eq!(state.players[0].move_points, 2, "Should gain 2 move points");

    // Check ExtendedExplore modifier was pushed
    use mk_types::modifier::RuleOverride;
    let has_rule = state.active_modifiers.iter().any(|m| matches!(&m.effect,
        ModifierEffect::RuleOverride { rule: RuleOverride::ExtendedExplore }
    ));
    assert!(has_rule, "ExtendedExplore rule override should be active");
}

// =========================================================================
// Scouts: ScoutPeek
// =========================================================================

#[test]
fn scouts_peek_enumerated_outside_combat() {
    let (state, undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");
    // Ensure draw piles are non-empty (they should be by default from create_solo_game)
    assert!(!state.enemy_tokens.green_draw.is_empty(), "green draw pile should be non-empty");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_peek = legal.actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_scout"
    ));
    assert!(has_peek, "ScoutPeek (index 1) should be available when draw piles are non-empty");
}

#[test]
fn scouts_peek_not_in_combat() {
    let (mut state, undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");
    state.combat = Some(Box::new(CombatState::default()));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_peek = legal.actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_scout"
    ));
    assert!(!has_peek, "ScoutPeek should NOT be available in combat");
}

#[test]
fn scouts_peek_not_enumerated_without_targets() {
    let (mut state, undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");

    // Clear ALL draw piles
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.gray_draw.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.white_draw.clear();
    state.enemy_tokens.red_draw.clear();

    // Also clear any face-down enemies on map
    for hex in state.map.hexes.values_mut() {
        hex.enemies.clear();
    }

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_peek = legal.actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_scout"
    ));
    assert!(!has_peek, "ScoutPeek should NOT be available when no targets exist");
}

#[test]
fn scouts_peek_pile_pushes_fame_modifier() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");
    assert!(!state.enemy_tokens.green_draw.is_empty());

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_scout"
    )).expect("ScoutPeek should be available");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should now have a UnitAbilityChoice pending with ScoutPeekPile options
    assert!(state.players[0].pending.has_active(), "Should have pending choice");
    if let Some(ActivePending::UnitAbilityChoice { ref options, .. }) = state.players[0].pending.active {
        let has_pile_option = options.iter().any(|o| matches!(o,
            mk_types::pending::UnitAbilityChoiceOption::ScoutPeekPile { .. }
        ));
        assert!(has_pile_option, "Should have ScoutPeekPile options");

        // Resolve the choice — pick the first pile option
        let (pile_idx, expected_token) = options
            .iter()
            .enumerate()
            .find_map(|(idx, o)| match o {
                mk_types::pending::UnitAbilityChoiceOption::ScoutPeekPile { color, .. } => {
                    let top = mk_data::enemy_piles::get_draw_pile(&state.enemy_tokens, *color)
                        .first()
                        .cloned()
                        .expect("selected draw pile should be non-empty");
                    Some((idx, top))
                }
                _ => None,
            })
            .unwrap();

        let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let resolve = legal2.actions.iter().find(|a| matches!(a,
            LegalAction::ResolveChoice { choice_index } if *choice_index == pile_idx
        )).expect("Should have resolve action for pile peek");

        let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

        // ScoutFameBonus modifier should preserve the exact peeked EnemyTokenId
        let has_exact_bonus = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::ScoutFameBonus { token_id, fame: 1 } if *token_id == expected_token
            )
        });
        assert!(
            has_exact_bonus,
            "ScoutFameBonus modifier should store exact peeked token {expected_token}"
        );
    } else {
        panic!("Expected UnitAbilityChoice pending");
    }
}

#[test]
fn scouts_peek_hex_pushes_fame_modifier_without_revealing() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");

    // Place a face-down enemy on a hex within distance 3 of player
    let player_pos = state.players[0].position.unwrap();
    let token_id = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 99));
    if let Some(hex) = state.map.hexes.get_mut(&player_pos.key()) {
        hex.enemies.push(mk_types::state::HexEnemy {
            token_id: token_id.clone(),
            color: mk_types::enums::EnemyColor::Green,
            is_revealed: false,
        });
    }

    // Clear draw piles so only hex target exists
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.gray_draw.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.white_draw.clear();
    state.enemy_tokens.red_draw.clear();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
        if unit_instance_id.as_str() == "unit_scout"
    )).expect("ScoutPeek should be available with face-down hex enemy");

    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Resolve the hex peek choice
    if let Some(ActivePending::UnitAbilityChoice { ref options, .. }) = state.players[0].pending.active {
        assert_eq!(options.len(), 1, "Should have exactly one hex target");
        assert!(matches!(options[0], mk_types::pending::UnitAbilityChoiceOption::ScoutPeekHex { .. }));

        let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let resolve = legal2.actions.iter().find(|a| matches!(a,
            LegalAction::ResolveChoice { choice_index: 0 }
        )).expect("Should have resolve action");

        let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal2.epoch);

        // Verify enemy NOT revealed on map
        let hex = state.map.hexes.get(&player_pos.key()).unwrap();
        assert!(!hex.enemies[0].is_revealed, "Enemy should NOT be revealed (private peek)");

        // ScoutFameBonus modifier should preserve the exact peeked EnemyTokenId
        let has_exact_bonus = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::ScoutFameBonus { token_id: mod_token, fame: 1 }
                if *mod_token == token_id
            )
        });
        assert!(
            has_exact_bonus,
            "ScoutFameBonus modifier should store exact peeked hex token {token_id}"
        );
    } else {
        panic!("Expected UnitAbilityChoice pending");
    }
}

#[test]
fn scouts_peek_excludes_substitute_brown_placeholder_while_keeping_real_unrevealed_brown() {
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");
    let player_pos = state.players[0].position.unwrap();
    let real_brown = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(
        mk_data::enemies::ENEMY_CRYPT_WORM,
        99,
    ));

    // Clear draw piles so only hex enemies can be Scout targets.
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.gray_draw.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.white_draw.clear();
    state.enemy_tokens.red_draw.clear();

    // 1. Only a face-down SUBSTITUTE_BROWN_TOKEN_ID on hex -> ScoutPeek must NOT enumerate.
    state.map.hexes.get_mut(&player_pos.key()).unwrap().enemies.push(
        mk_types::state::HexEnemy {
            token_id: mk_types::ids::EnemyTokenId::from(
                mk_data::enemy_piles::SUBSTITUTE_BROWN_TOKEN_ID,
            ),
            color: mk_types::enums::EnemyColor::Brown,
            is_revealed: false,
        },
    );
    let legal_only_sub = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_only_sub.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
            if unit_instance_id.as_str() == "unit_scout"
        )),
        "ScoutPeek must not enumerate when only SUBSTITUTE_BROWN_TOKEN_ID is present"
    );

    // 2. Add a real face-down Brown token at enemy_index 1 -> only index 1 is offered.
    state.map.hexes.get_mut(&player_pos.key()).unwrap().enemies.push(
        mk_types::state::HexEnemy {
            token_id: real_brown.clone(),
            color: mk_types::enums::EnemyColor::Brown,
            is_revealed: false,
        },
    );
    let legal_mixed = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal_mixed
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
                if unit_instance_id.as_str() == "unit_scout"
            )
        })
        .expect("ScoutPeek should be available when a real face-down Brown token exists");
    apply_legal_action(&mut state, &mut undo, 0, action, legal_mixed.epoch).unwrap();

    let Some(ActivePending::UnitAbilityChoice { ref options, .. }) = state.players[0].pending.active
    else {
        panic!("Expected UnitAbilityChoice pending");
    };
    assert_eq!(
        options,
        &vec![mk_types::pending::UnitAbilityChoiceOption::ScoutPeekHex {
            coord: player_pos,
            enemy_index: 1,
            fame_bonus: 1,
        }]
    );
}

/// Shared test helper: enter Attack phase against `tokens` on `combat_hex`,
/// select `target_indices`, resolve one physical attack, and optionally end combat.
fn defeat_combat_tokens_via_attack(
    state: &mut GameState,
    undo: &mut UndoStack,
    tokens: &[mk_types::ids::EnemyTokenId],
    combat_hex: Option<HexCoord>,
    target_indices: &[usize],
    end_combat_after: bool,
) {
    crate::combat::execute_enter_combat(
        state,
        0,
        tokens,
        false,
        combat_hex,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;

    for &idx in target_indices {
        let legal_sel = enumerate_legal_actions_with_undo(state, 0, undo);
        let select = legal_sel
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetSelect { index } if *index == idx))
            .expect("SubsetSelect should be legal");
        apply_legal_action(state, undo, 0, select, legal_sel.epoch).unwrap();
    }
    if state.players[0].pending.has_active() {
        let legal_confirm = enumerate_legal_actions_with_undo(state, 0, undo);
        let confirm = legal_confirm
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetConfirm))
            .expect("SubsetConfirm should be legal");
        apply_legal_action(state, undo, 0, confirm, legal_confirm.epoch).unwrap();
    }

    let legal_atk = enumerate_legal_actions_with_undo(state, 0, undo);
    let attack = legal_atk
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveAttack))
        .expect("ResolveAttack should be legal");
    apply_legal_action(state, undo, 0, attack, legal_atk.epoch).unwrap();

    if end_combat_after {
        let legal_end = enumerate_legal_actions_with_undo(state, 0, undo);
        let end = legal_end
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::EndCombatPhase))
            .expect("EndCombatPhase should be legal");
        apply_legal_action(state, undo, 0, end, legal_end.epoch).unwrap();
    }
}

/// Shared test helper: activate `unit_instance_id` ability 1 (ScoutPeek) and pick `choose_option`.
fn activate_scout_peek_choice(
    state: &mut GameState,
    undo: &mut UndoStack,
    unit_instance_id: &str,
    choose_option: impl Fn(&mk_types::pending::UnitAbilityChoiceOption) -> bool,
) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    let activate = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id: id, ability_index: 1, .. }
                if id.as_str() == unit_instance_id
            )
        })
        .expect("ScoutPeek should be available");
    apply_legal_action(state, undo, 0, activate, legal.epoch).unwrap();

    let choice_idx = match &state.players[0].pending.active {
        Some(ActivePending::UnitAbilityChoice { options, .. }) => options
            .iter()
            .position(choose_option)
            .expect("expected ScoutPeek option"),
        other => panic!("Expected UnitAbilityChoice pending, got {:?}", other),
    };
    let legal2 = enumerate_legal_actions_with_undo(state, 0, undo);
    let resolve = legal2
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveChoice { choice_index } if *choice_index == choice_idx))
        .expect("ResolveChoice should exist");
    apply_legal_action(state, undo, 0, resolve, legal2.epoch).unwrap();
}

#[test]
fn scouts_fame_bonus_matches_peeked_token_only_and_consumes_on_defeat() {
    const UNIT_SCOUT_ID: &str = "unit_scout";
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, UNIT_SCOUT_ID);
    state.players[0].fame = 0;

    let player_pos = state.players[0].position.unwrap();
    let peeked_token = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    let unpeeked_token = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2));

    for hex in state.map.hexes.values_mut() {
        hex.enemies.clear();
    }
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.gray_draw.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.white_draw.clear();
    state.enemy_tokens.red_draw.clear();

    let hex = state.map.hexes.get_mut(&player_pos.key()).unwrap();
    hex.enemies.push(mk_types::state::HexEnemy {
        token_id: peeked_token.clone(),
        color: mk_types::enums::EnemyColor::Green,
        is_revealed: false,
    });
    hex.enemies.push(mk_types::state::HexEnemy {
        token_id: unpeeked_token.clone(),
        color: mk_types::enums::EnemyColor::Green,
        is_revealed: false,
    });

    activate_scout_peek_choice(&mut state, &mut undo, UNIT_SCOUT_ID, |o| {
        matches!(
            o,
            mk_types::pending::UnitAbilityChoiceOption::ScoutPeekHex {
                coord,
                enemy_index: 0,
                ..
            } if *coord == player_pos
        )
    });

    // 1. Defeating the UNPEEKED copy (prowlers_2) must pay 0 Scout bonus (only Prowlers base fame = 2).
    defeat_combat_tokens_via_attack(
        &mut state,
        &mut undo,
        std::slice::from_ref(&unpeeked_token),
        Some(player_pos),
        &[0],
        true,
    );
    assert_eq!(
        state.players[0].fame, 2,
        "Defeating unpeeked prowlers_2 must not trigger ScoutFameBonus for prowlers_1"
    );
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::ScoutFameBonus { token_id, .. } if *token_id == peeked_token
        )),
        "ScoutFameBonus for prowlers_1 must remain unconsumed after defeating prowlers_2"
    );

    // 2. Defeating the PEEKED copy (prowlers_1) must pay base fame (2) + Scout bonus (1) = 3 and consume it.
    defeat_combat_tokens_via_attack(
        &mut state,
        &mut undo,
        std::slice::from_ref(&peeked_token),
        Some(player_pos),
        &[0],
        true,
    );
    assert_eq!(
        state.players[0].fame, 5,
        "Defeating peeked prowlers_1 must award base fame (2) + Scout bonus (1)"
    );
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(&m.effect, ModifierEffect::ScoutFameBonus { .. })),
        "ScoutFameBonus for prowlers_1 must be consumed after defeating prowlers_1"
    );

    // 3. Defeating prowlers_1 again in the same turn (EncounterOnly / reshuffled) must pay only base fame (2).
    defeat_combat_tokens_via_attack(
        &mut state,
        &mut undo,
        std::slice::from_ref(&peeked_token),
        Some(player_pos),
        &[0],
        true,
    );
    assert_eq!(
        state.players[0].fame, 7,
        "Consumed ScoutFameBonus must not re-trigger on a subsequent defeat of prowlers_1"
    );
}

#[test]
fn scouts_peek_pile_matches_exact_encounter_only_token_and_consumes_on_defeat() {
    const UNIT_SCOUT_ID: &str = "unit_scout";
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, UNIT_SCOUT_ID);
    state.players[0].fame = 0;

    let peeked_token = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    let unpeeked_token = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2));

    for hex in state.map.hexes.values_mut() {
        hex.enemies.clear();
    }
    state.enemy_tokens.green_draw = vec![peeked_token.clone(), unpeeked_token.clone()];
    state.enemy_tokens.gray_draw.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.white_draw.clear();
    state.enemy_tokens.red_draw.clear();

    activate_scout_peek_choice(&mut state, &mut undo, UNIT_SCOUT_ID, |o| {
        matches!(
            o,
            mk_types::pending::UnitAbilityChoiceOption::ScoutPeekPile {
                color: mk_types::enums::EnemyColor::Green,
                ..
            }
        )
    });

    // EncounterOnly (combat_hex = None) preserves token identity for prowlers_2 -> 0 Scout bonus.
    defeat_combat_tokens_via_attack(
        &mut state,
        &mut undo,
        std::slice::from_ref(&unpeeked_token),
        None,
        &[0],
        true,
    );
    assert_eq!(state.players[0].fame, 2);

    // EncounterOnly with peeked prowlers_1 pays base (2) + Scout (1) = 3 and consumes the modifier.
    defeat_combat_tokens_via_attack(
        &mut state,
        &mut undo,
        std::slice::from_ref(&peeked_token),
        None,
        &[0],
        true,
    );
    assert_eq!(state.players[0].fame, 5);
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(&m.effect, ModifierEffect::ScoutFameBonus { .. })),
        "ScoutFameBonus should be consumed after EncounterOnly defeat of peeked token"
    );

    // Second defeat of prowlers_1 pays base fame (2) only.
    defeat_combat_tokens_via_attack(
        &mut state,
        &mut undo,
        std::slice::from_ref(&peeked_token),
        None,
        &[0],
        true,
    );
    assert_eq!(state.players[0].fame, 7);
}

#[test]
fn scouts_peek_pile_ignores_summoned_matching_token_and_preserves_bonus() {
    const UNIT_SCOUT_ID: &str = "unit_scout";
    const MOD_BURNING_SHIELD: &str = "mod_burning_shield";
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, UNIT_SCOUT_ID);
    state.players[0].fame = 0;

    let peeked_brown_token =
        mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
    let summoner_token =
        mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1));

    for hex in state.map.hexes.values_mut() {
        hex.enemies.clear();
    }
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.gray_draw.clear();
    state.enemy_tokens.brown_draw = vec![peeked_brown_token.clone()];
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.white_draw.clear();
    state.enemy_tokens.red_draw.clear();

    // Peek the top of the Brown draw pile (minotaur_1).
    activate_scout_peek_choice(&mut state, &mut undo, UNIT_SCOUT_ID, |o| {
        matches!(
            o,
            mk_types::pending::UnitAbilityChoiceOption::ScoutPeekPile {
                color: mk_types::enums::EnemyColor::Brown,
                ..
            }
        )
    });

    // Enter combat with Orc Summoners in RangedSiege and advance to Block so it summons minotaur_1.
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        std::slice::from_ref(&summoner_token),
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let legal_phase = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_ranged = legal_phase
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .expect("EndCombatPhase should advance to Block");
    apply_legal_action(&mut state, &mut undo, 0, end_ranged, legal_phase.epoch).unwrap();

    // Confirm the summoned combat enemy carries the exact peeked minotaur_1 token identity.
    let summoned_instance_id = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.is_summoned() && e.token_id() == Some(&peeked_brown_token))
        .expect("Orc Summoners should summon minotaur_1 from brown_draw")
        .instance_id
        .clone();

    // Destroy the summoned minotaur_1 via BurningShieldMode::Destroy on DeclareBlock.
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_BURNING_SHIELD),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_BURNING_SHIELD),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: ModifierEffect::BurningShieldActive {
            mode: mk_types::modifier::BurningShieldMode::Destroy,
            block_value: 0,
            attack_value: 0,
        },
        created_at_round: state.round,
        created_by_player_id: pid,
    });
    state.players[0].combat_accumulator.block_elements.physical = 10;

    let legal_blk = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let block_action = legal_blk
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
                if *enemy_instance_id == summoned_instance_id
            )
        })
        .expect("DeclareBlock for summoned minotaur_1 should be legal");
    apply_legal_action(&mut state, &mut undo, 0, block_action, legal_blk.epoch).unwrap();

    // Confirm the summoned Minotaur actually entered defeat settlement via Destroy.
    let summoned_enemy = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.instance_id == summoned_instance_id)
        .expect("summoned minotaur_1 should still be present in combat state");
    assert!(
        summoned_enemy.is_defeated,
        "BurningShieldMode::Destroy must defeat the summoned minotaur_1"
    );

    // Summoned defeat must award 0 fame AND must NOT consume the ScoutFameBonus for minotaur_1.
    assert_eq!(state.players[0].fame, 0);
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::ScoutFameBonus { token_id, fame: 1 } if *token_id == peeked_brown_token
        )),
        "Defeating a summoned copy of minotaur_1 must not consume ScoutFameBonus"
    );
}

#[test]
fn scouts_fame_bonus_consumes_independently_and_restores_on_undo() {
    const UNIT_SCOUT_1: &str = "unit_scout_1";
    const UNIT_SCOUT_2: &str = "unit_scout_2";
    let (mut state, mut undo) = setup_complex_unit(UNIT_SCOUTS, UNIT_SCOUT_1);
    state
        .players[0]
        .units
        .push(crate::make_unit(UNIT_SCOUT_2, UNIT_SCOUTS, 1, false));
    state.players[0].fame = 0;

    let player_pos = state.players[0].position.unwrap();
    let token_1 = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    let token_2 = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2));

    for hex in state.map.hexes.values_mut() {
        hex.enemies.clear();
    }
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.gray_draw.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.white_draw.clear();
    state.enemy_tokens.red_draw.clear();

    let hex = state.map.hexes.get_mut(&player_pos.key()).unwrap();
    hex.enemies.push(mk_types::state::HexEnemy {
        token_id: token_1.clone(),
        color: mk_types::enums::EnemyColor::Green,
        is_revealed: false,
    });
    hex.enemies.push(mk_types::state::HexEnemy {
        token_id: token_2.clone(),
        color: mk_types::enums::EnemyColor::Green,
        is_revealed: false,
    });

    // Peek prowlers_1 with Scout 1 and prowlers_2 with Scout 2.
    activate_scout_peek_choice(&mut state, &mut undo, UNIT_SCOUT_1, |o| {
        matches!(
            o,
            mk_types::pending::UnitAbilityChoiceOption::ScoutPeekHex {
                coord,
                enemy_index: 0,
                ..
            } if *coord == player_pos
        )
    });
    activate_scout_peek_choice(&mut state, &mut undo, UNIT_SCOUT_2, |o| {
        matches!(
            o,
            mk_types::pending::UnitAbilityChoiceOption::ScoutPeekHex {
                coord,
                enemy_index: 1,
                ..
            } if *coord == player_pos
        )
    });

    // Enter combat with both tokens, defeat ONLY prowlers_1, and stay in Attack phase for Undo.
    defeat_combat_tokens_via_attack(
        &mut state,
        &mut undo,
        &[token_1.clone(), token_2.clone()],
        Some(player_pos),
        &[0],
        false,
    );
    assert_eq!(state.players[0].fame, 3, "prowlers_1 base (2) + Scout (1)");
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::ScoutFameBonus { token_id, .. } if *token_id == token_1
        )),
        "ScoutFameBonus for prowlers_1 should be consumed"
    );
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::ScoutFameBonus { token_id, .. } if *token_id == token_2
        )),
        "ScoutFameBonus for prowlers_2 must remain active"
    );

    // Undo ResolveAttack: both fame and the consumed ScoutFameBonus for prowlers_1 must be restored.
    let legal_undo = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let undo_action = legal_undo
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Undo))
        .expect("Undo should be legal after ResolveAttack");
    apply_legal_action(&mut state, &mut undo, 0, undo_action, legal_undo.epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::ScoutFameBonus { token_id, .. } if *token_id == token_1
        )),
        "Undo must restore the consumed ScoutFameBonus for prowlers_1"
    );

    // Undo SubsetConfirm and SubsetSelect(0) so target selection is clear before combined attack.
    while state.combat.as_ref().unwrap().declared_attack_targets.is_some()
        || state.players[0].pending.has_active()
    {
        let legal_undo_step = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let undo_step = legal_undo_step
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::Undo))
            .expect("Undo should clear prior target selection");
        apply_legal_action(&mut state, &mut undo, 0, undo_step, legal_undo_step.epoch).unwrap();
    }

    for idx in [0usize, 1usize] {
        let legal_sel = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let select = legal_sel
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetSelect { index } if *index == idx))
            .expect("SubsetSelect should be legal");
        apply_legal_action(&mut state, &mut undo, 0, select, legal_sel.epoch).unwrap();
    }
    if state.players[0].pending.has_active() {
        let legal_confirm = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let confirm = legal_confirm
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetConfirm))
            .expect("SubsetConfirm should be legal");
        apply_legal_action(&mut state, &mut undo, 0, confirm, legal_confirm.epoch).unwrap();
    }
    let legal_atk = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let attack = legal_atk
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveAttack))
        .expect("ResolveAttack should be legal for combined attack");
    apply_legal_action(&mut state, &mut undo, 0, attack, legal_atk.epoch).unwrap();

    // Combined defeat of both peeked tokens pays 2*(2 base + 1 Scout) = 6 and consumes both bonuses.
    assert_eq!(state.players[0].fame, 6);
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(&m.effect, ModifierEffect::ScoutFameBonus { .. })),
        "Both ScoutFameBonus modifiers should be consumed after combined defeat"
    );
}

#[test]
fn scouts_siege_still_works_in_combat() {
    // Scouts ability 0 (siege) should still work in combat
    let (mut state, undo) = setup_complex_unit(UNIT_SCOUTS, "unit_scout");
    state.combat = Some(Box::new(CombatState::default()));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_siege = legal.actions.iter().any(|a| matches!(a,
        LegalAction::ActivateUnit { unit_instance_id, ability_index: 0, .. }
        if unit_instance_id.as_str() == "unit_scout"
    ));
    assert!(has_siege, "Scouts Siege Attack (index 0) should be available in RangedSiege phase");
}

#[test]
fn shocktroops_taunt_redirects_damage_through_combat_completion() {
    const INST_SHOCKTROOPS: &str = "unit_st";
    const INST_PEASANTS: &str = "unit_p";
    const TAUNT_ABILITY_IDX: usize = 2;

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, INST_SHOCKTROOPS, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    state.players[0].hand.push(CardId::from(CARD_RAGE));
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate Taunt on Shocktroops
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .expect("Taunt should be available")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();

    // Advance Block -> AssignDamage
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .expect("EndCombatPhase should be available")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);

    // Only Shocktroops should be legal in AssignDamage; Hero and Peasants must be excluded
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let assign_redirect = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS
            )
        })
        .expect("Redirect target Shocktroops must be offered")
        .clone();
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToHero { .. })),
        "Hero assignment must not be offered when Taunt redirect target is eligible"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignDamageToUnit { unit_instance_id, .. }
            if unit_instance_id.as_str() == INST_PEASANTS
        )),
        "Other unit must not be offered when Taunt redirect target is eligible"
    );
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::EndCombatPhase)),
        "EndCombatPhase must wait for redirected damage assignment"
    );

    // Assign damage to Shocktroops (4 - 3 = 1 Physical wounds non-resistant Shocktroops, 0 leftover), then advance to Attack
    apply_legal_action(&mut state, &mut undo, 0, &assign_redirect, legal.epoch).unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_assign = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .expect("EndCombatPhase should be available after damage assignment")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_assign, legal.epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Defeat enemy and complete combat
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_rage = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE))
        .expect("Powered Rage should be playable in Attack phase")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &play_rage, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let select = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::SubsetSelect { index: 0 }))
        .expect("SubsetSelect should be offered")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &select, legal.epoch).unwrap();

    if state.players[0].pending.has_active() {
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let confirm = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetConfirm))
            .expect("SubsetConfirm should be offered")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &confirm, legal.epoch).unwrap();
    }

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveAttack))
        .expect("ResolveAttack should be offered")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &resolve, legal.epoch).unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_attack = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .expect("EndCombatPhase should complete combat")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_attack, legal.epoch).unwrap();
    assert!(state.combat.is_none(), "Combat should complete cleanly");
}

#[test]
fn shocktroops_taunt_overrides_assassination_and_falls_back_to_hero_only() {
    const INST_SHOCKTROOPS: &str = "unit_st";
    const INST_PEASANTS: &str = "unit_p";
    const TAUNT_ABILITY_IDX: usize = 2;

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, INST_SHOCKTROOPS, &[ENEMY_ORC_TRACKER]);
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

    // Taunt overrides Assassination: ONLY Shocktroops is legal
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let unit_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::AssignDamageToUnit { .. }))
        .collect();
    assert_eq!(unit_actions.len(), 1);
    assert!(matches!(
        unit_actions[0],
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
        if unit_instance_id.as_str() == INST_SHOCKTROOPS
    ));
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { .. })));

    // If Shocktroops becomes wounded before assignment, fallback must STILL obey Assassination (Hero only)
    state.players[0].units[0].wounded = true;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 0 })));
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
        "Assassination must still exclude non-redirected Peasants when redirect target is ineligible"
    );
}

#[test]
fn shocktroops_taunt_multi_attack_wounding_redirect_falls_back_for_second_attack() {
    const INST_SHOCKTROOPS: &str = "unit_st";
    const INST_PEASANTS: &str = "unit_p";
    const ENEMY_INST: &str = "enemy_0";
    const MOD_ID: &str = "test_attack_boost";
    const TAUNT_ABILITY_IDX: usize = 2;

    // Heroes attacks: [5, 3]; +2 boost => [7, 5]; Taunt -3 => [4, 2]
    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, INST_SHOCKTROOPS, &[ENEMY_HEROES]);
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_ID),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: ENEMY_INST.to_string(),
        },
        effect: ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Attack,
            amount: 2,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

    // Attack 0 (damage 4 > armor 3): ONLY Shocktroops
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let attack0 = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS
            )
        })
        .expect("Attack 0 should redirect to Shocktroops")
        .clone();
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { .. })));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
        if unit_instance_id.as_str() == INST_PEASANTS
    )));
    apply_legal_action(&mut state, &mut undo, 0, &attack0, legal.epoch).unwrap();
    assert!(state.players[0].units[0].wounded, "4 damage should wound Shocktroops (armor 3)");

    // Remaining 1 damage from Attack 0 falls back to Hero + Peasants (Shocktroops is now wounded)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 0 })));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
        if unit_instance_id.as_str() == INST_PEASANTS
    )));
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        legal.epoch,
    )
    .unwrap();

    // Attack 1 (damage 2): Shocktroops is wounded -> falls back to Hero + Peasants
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 1 })));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 1, unit_instance_id }
        if unit_instance_id.as_str() == INST_PEASANTS
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
        if unit_instance_id.as_str() == INST_SHOCKTROOPS
    )));
}

#[test]
fn shocktroops_taunt_multi_attack_non_wounding_and_blocked_first_attack() {
    const INST_SHOCKTROOPS: &str = "unit_st";
    const INST_PEASANTS: &str = "unit_p";
    const ENEMY_INST: &str = "enemy_0";
    const TAUNT_ABILITY_IDX: usize = 2;

    // Elemental Priests [3 Fire, 3 Ice] in Blue City => [5 Fire, 5 Ice]; Taunt -3 => [2 Fire, 2 Ice]
    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, INST_SHOCKTROOPS, &[ENEMY_ELEMENTAL_PRIESTS]);
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    {
        let combat = state.combat.as_mut().unwrap();
        combat.city_color = Some(BasicManaColor::Blue);
        combat.enemies[0].is_required_for_conquest = true;
        combat.phase = CombatPhase::Block;
    }

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();

    // Branch A: both attacks unblocked. Attack 0 (2 Fire) is forced to Shocktroops and wounds it
    // (absorbing all 2, 0 leftover). Attack 1 (2 Ice) then falls back to Hero + Peasants.
    let mut both_unblocked_state = state.clone();
    let mut both_unblocked_undo = undo.clone();
    let legal = enumerate_legal_actions_with_undo(&both_unblocked_state, 0, &both_unblocked_undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut both_unblocked_state, &mut both_unblocked_undo, 0, &end_block, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&both_unblocked_state, 0, &both_unblocked_undo);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { .. })));
    let assign_atk0 = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS
            )
        })
        .expect("Attack 0 must redirect to unwounded Shocktroops")
        .clone();
    apply_legal_action(&mut both_unblocked_state, &mut both_unblocked_undo, 0, &assign_atk0, legal.epoch).unwrap();
    assert!(both_unblocked_state.players[0].units[0].wounded);

    let legal = enumerate_legal_actions_with_undo(&both_unblocked_state, 0, &both_unblocked_undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 1 })));
    let assign_atk1 = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 1, unit_instance_id }
                if unit_instance_id.as_str() == INST_PEASANTS
            )
        })
        .expect("Attack 1 must fall back to Peasants once Shocktroops is wounded")
        .clone();
    apply_legal_action(&mut both_unblocked_state, &mut both_unblocked_undo, 0, &assign_atk1, legal.epoch).unwrap();
    let legal = enumerate_legal_actions_with_undo(&both_unblocked_state, 0, &both_unblocked_undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::EndCombatPhase)));

    // Branch B: Attack 0 (Fire 2) blocked with Ice 2 in Block phase -> Attack 1 (Ice 2) still redirected to Shocktroops
    state.players[0].combat_accumulator.block_elements.ice = 2;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let block_attack0 = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
                if enemy_instance_id.as_str() == ENEMY_INST
            )
        })
        .expect("Fire block 2 should block Attack 0")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &block_attack0, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 1, unit_instance_id }
        if unit_instance_id.as_str() == INST_SHOCKTROOPS
    )));
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { .. })));
}

#[test]
fn shocktroops_taunt_wounded_or_destroyed_redirect_target_falls_back() {
    const INST_SHOCKTROOPS: &str = "unit_st";
    const INST_PEASANTS: &str = "unit_p";
    const TAUNT_ABILITY_IDX: usize = 2;

    // Subcase A: Shocktroops wounded by earlier enemy in AssignDamage -> redirected enemy falls back
    let (mut state, mut undo) = setup_select_enemy_combat(
        UNIT_SHOCKTROOPS,
        INST_SHOCKTROOPS,
        &[ENEMY_ORC_STONETHROWERS, ENEMY_PROWLERS],
    );
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();

    // Target prowlers (index 1)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let pick_prowlers = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 }))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &pick_prowlers, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

    // Assign enemy 0 (Stonethrowers 7 dmg) to Shocktroops -> wounds Shocktroops
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let wound_st = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &wound_st, legal.epoch).unwrap();
    assert!(state.players[0].units[0].wounded);

    // Assign remaining 4 carryover from enemy 0 (7 - 3 = 4) to Hero so enemy 1 comes up next.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        legal.epoch,
    )
    .unwrap();

    // Now enemy 1 (Prowlers) falls back to Hero + Peasants
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { enemy_index: 1, attack_index: 0 })));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 1, attack_index: 0, unit_instance_id }
        if unit_instance_id.as_str() == INST_PEASANTS
    )));

    // Subcase B: Shocktroops destroyed by earlier Medusa Paralyze -> redirected enemy falls back
    let (mut state_b, mut undo_b) = setup_select_enemy_combat(
        UNIT_SHOCKTROOPS,
        INST_SHOCKTROOPS,
        &[ENEMY_MEDUSA, ENEMY_PROWLERS],
    );
    state_b.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state_b.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state_b, &mut undo_b, 0, &taunt, legal.epoch).unwrap();
    let legal = enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    let pick_prowlers = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 }))
        .unwrap()
        .clone();
    apply_legal_action(&mut state_b, &mut undo_b, 0, &pick_prowlers, legal.epoch).unwrap();
    let legal = enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state_b, &mut undo_b, 0, &end_block, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    let destroy_st = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state_b, &mut undo_b, 0, &destroy_st, legal.epoch).unwrap();
    assert!(!state_b.players[0]
        .units
        .iter()
        .any(|u| u.instance_id.as_str() == INST_SHOCKTROOPS));

    // Finish Medusa's remaining 3 carryover damage on Hero so enemy 1 comes up next.
    let legal = enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    apply_legal_action(
        &mut state_b,
        &mut undo_b,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        legal.epoch,
    )
    .unwrap();

    let legal = enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { enemy_index: 1, attack_index: 0 })));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 1, attack_index: 0, unit_instance_id }
        if unit_instance_id.as_str() == INST_PEASANTS
    )));

    // Subcase C: Only Shocktroops exists, wounded before Block ends -> auto-assigns to Hero
    let (mut state_c, mut undo_c) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, INST_SHOCKTROOPS, &[ENEMY_PROWLERS]);
    state_c.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let legal = enumerate_legal_actions_with_undo(&state_c, 0, &undo_c);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state_c, &mut undo_c, 0, &taunt, legal.epoch).unwrap();
    state_c.players[0].units[0].wounded = true;

    let legal = enumerate_legal_actions_with_undo(&state_c, 0, &undo_c);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state_c, &mut undo_c, 0, &end_block, legal.epoch).unwrap();
    assert_eq!(state_c.combat.as_ref().unwrap().wounds_this_combat, 1);
    let legal = enumerate_legal_actions_with_undo(&state_c, 0, &undo_c);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::EndCombatPhase)));
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { .. } | LegalAction::AssignDamageToUnit { .. })));
}

#[test]
fn shocktroops_taunt_rejects_unsupported_manual_assignments_and_coop_cross_player() {
    use std::collections::BTreeMap;

    const INST_SHOCKTROOPS: &str = "unit_st";
    const INST_PEASANTS: &str = "unit_p";
    const INST_P1_PEASANTS: &str = "p1_unit_p";
    const TAUNT_ABILITY_IDX: usize = 2;

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, INST_SHOCKTROOPS, &[ENEMY_PROWLERS]);
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

    // 1) Manual AssignDamageToHero rejected while redirect target is eligible (no spurious Undo snapshot)
    let undo_depth_before = undo.depth();
    let epoch = state.action_epoch;
    let hero_err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    );
    assert!(hero_err.is_err());
    assert_eq!(undo.depth(), undo_depth_before);

    // 2) Manual AssignDamageToUnit to non-redirected Peasants rejected (no spurious Undo snapshot)
    let other_unit_err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(INST_PEASANTS),
        },
        epoch,
    );
    assert!(other_unit_err.is_err());
    assert_eq!(undo.depth(), undo_depth_before);

    // 3) Manual AssignDamageToUnit with !combat.units_allowed rejected
    let mut no_units_state = state.clone();
    no_units_state.combat.as_mut().unwrap().units_allowed = false;
    let mut no_units_undo = UndoStack::new();
    let no_units_epoch = no_units_state.action_epoch;
    assert!(apply_legal_action(
        &mut no_units_state,
        &mut no_units_undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(INST_SHOCKTROOPS),
        },
        no_units_epoch,
    )
    .is_err());

    // 4) Manual AssignDamageToUnit with wounded unit rejected
    let mut wounded_state = state.clone();
    wounded_state.players[0].units[0].wounded = true;
    wounded_state.players[0].units[1].wounded = true;
    let mut wounded_undo = UndoStack::new();
    let wounded_epoch = wounded_state.action_epoch;
    assert!(apply_legal_action(
        &mut wounded_state,
        &mut wounded_undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(INST_PEASANTS),
        },
        wounded_epoch,
    )
    .is_err());

    // 5) Cooperative combat: player 0 cannot Taunt player 1's assigned enemy, and
    // cross-player redirect entry falls back to normal legality for player 1.
    let mut coop_state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    coop_state.round_phase = RoundPhase::PlayerTurns;
    coop_state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_SHOCKTROOPS),
        unit_id: UnitId::from(UNIT_SHOCKTROOPS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    coop_state.players[1].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_P1_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
    ];
    crate::combat::execute_enter_combat(
        &mut coop_state,
        0,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    {
        let combat = coop_state.combat.as_mut().unwrap();
        let mut assignments = BTreeMap::new();
        assignments.insert(
            coop_state.players[0].id.as_str().to_string(),
            vec![combat.enemies[0].instance_id.as_str().to_string()],
        );
        assignments.insert(
            coop_state.players[1].id.as_str().to_string(),
            vec![combat.enemies[1].instance_id.as_str().to_string()],
        );
        combat.enemy_assignments = Some(assignments);
        combat.phase = CombatPhase::Block;
    }

    let mut coop_undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&coop_state, 0, &coop_undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut coop_state, &mut coop_undo, 0, &taunt, legal.epoch).unwrap();
    assert!(!coop_state.players[0].pending.has_active(), "Should auto-resolve onto player 0's sole enemy");
    assert!(coop_state
        .combat
        .as_ref()
        .unwrap()
        .damage_redirects
        .contains_key("enemy_0"));
    assert!(!coop_state
        .combat
        .as_ref()
        .unwrap()
        .damage_redirects
        .contains_key("enemy_1"));

    // Even if a redirect points enemy_1 to player 0's unit, player 1 falls back to normal legality
    {
        let combat = coop_state.combat.as_mut().unwrap();
        combat
            .damage_redirects
            .insert("enemy_1".to_string(), INST_SHOCKTROOPS.to_string());
        combat.enemies[0].attacks_damage_assigned[0] = true;
        combat.phase = CombatPhase::AssignDamage;
        combat.cooperative_participants = vec![
            coop_state.players[0].id.clone(),
            coop_state.players[1].id.clone(),
        ];
        combat.active_cooperative_participant_idx = Some(1);
    }
    let p1_legal = enumerate_legal_actions_with_undo(&coop_state, 1, &coop_undo);
    assert!(p1_legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { enemy_index: 1, attack_index: 0 })));
    assert!(p1_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 1, attack_index: 0, unit_instance_id }
        if unit_instance_id.as_str() == INST_P1_PEASANTS
    )));
}

#[test]
fn shocktroops_taunt_undo_restores_redirect_and_clears_redirect() {
    const INST_SHOCKTROOPS: &str = "unit_st";
    const INST_PEASANTS: &str = "unit_p";
    const TAUNT_ABILITY_IDX: usize = 2;

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, INST_SHOCKTROOPS, &[ENEMY_ORC_STONETHROWERS]);
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(INST_PEASANTS),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate Taunt then Undo -> clears damage_redirects
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();
    assert!(state
        .combat
        .as_ref()
        .unwrap()
        .damage_redirects
        .contains_key("enemy_0"));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let undo_act = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Undo))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &undo_act, legal.epoch).unwrap();
    assert!(state.combat.as_ref().unwrap().damage_redirects.is_empty());

    // Re-apply Taunt, enter AssignDamage, assign to Shocktroops (wounding it), then Undo
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let taunt = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index, .. }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS && *ability_index == TAUNT_ABILITY_IDX
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &taunt, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let end_block = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::EndCombatPhase))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let assign_st = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
                if unit_instance_id.as_str() == INST_SHOCKTROOPS
            )
        })
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &assign_st, legal.epoch).unwrap();
    assert!(state.players[0].units[0].wounded);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let undo_assign = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Undo))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &undo_assign, legal.epoch).unwrap();

    assert!(!state.players[0].units[0].wounded);
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
        if unit_instance_id.as_str() == INST_SHOCKTROOPS
    )));
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignDamageToHero { .. })));
}

// =========================================================================
// Issue #1262: Heroes assault & Thugs damage influence payment enforcement
// =========================================================================

fn setup_assault_combat_with_units(
    units: Vec<mk_types::state::PlayerUnit>,
    influence: u32,
    phase: CombatPhase,
) -> (GameState, UndoStack) {
    let mut state = setup_game(vec![CARD_MARCH]);
    let origin = state.players[0].position.unwrap();
    state.players[0].influence_points = influence;
    state.players[0].units = units.into_iter().collect();

    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        true,
        None,
        Default::default(),
    )
    .unwrap();
    let combat = state.combat.as_mut().unwrap();
    combat.assault_origin = Some(origin);
    combat.enemies[0].is_required_for_conquest = true;
    combat.phase = phase;
    (state, UndoStack::new())
}

#[test]
fn issue_1262_all_hero_types_gated_and_enabled_in_block_and_attack_phases() {
    use mk_data::units::UNIT_HEROES;
    use mk_types::ids::UnitInstanceId;

    let hero_cases: &[(&str, usize, usize, Option<ManaColor>)] = &[
        // (unit_id, block_ability_idx, attack_ability_idx, extra_mana)
        // hero_blue: [0]=Atk5, [1]=Blk5, [2]=Inf5, [3]=Blk8 CF (Blue)
        (UNIT_HERO_BLUE, 3, 0, Some(ManaColor::Blue)),
        // hero_red: [0]=Atk5, [1]=Blk5, [2]=Inf5, [3]=Atk6 CF (Red)
        (UNIT_HERO_RED, 1, 3, Some(ManaColor::Red)),
        // hero_green: [0]=Atk5, [1]=Blk5, [2]=Inf5, [3]=Heal4 (Green)
        (UNIT_HERO_GREEN, 1, 0, None),
        // hero_white: [0]=Atk5, [1]=Blk5, [2]=Inf5, [3]=Rng7 (White, usable in Attack)
        (UNIT_HERO_WHITE, 1, 3, Some(ManaColor::White)),
        // generic heroes: [0]=Atk5, [1]=Blk5, [2]=Inf5
        (UNIT_HEROES, 1, 0, None),
    ];

    for &(unit_id, block_idx, attack_idx, mana) in hero_cases {
        for &(phase, ability_idx) in &[
            (CombatPhase::Block, block_idx),
            (CombatPhase::Attack, attack_idx),
        ] {
            let inst_id = "unit_hero";
            let (mut state, mut undo) = setup_assault_combat_with_units(
                vec![crate::make_unit(inst_id, unit_id, 3, false)],
                2,
                phase,
            );
            if let Some(color) = mana {
                state.players[0].pure_mana.push(mk_types::state::ManaToken {
                    color,
                    source: mk_types::state::ManaTokenSource::Effect,
                    cannot_power_spells: false,
                });
            }

            // Before payment: PayHeroesAssaultInfluence offered, ActivateUnit blocked
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                legal
                    .actions
                    .iter()
                    .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)),
                "{unit_id} in {phase:?}: PayHeroesAssaultInfluence must be offered"
            );
            assert!(
                !legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::ActivateUnit { unit_instance_id, .. }
                    if unit_instance_id.as_str() == inst_id
                )),
                "{unit_id} in {phase:?}: ActivateUnit must be excluded before payment"
            );
            assert!(
                apply_legal_action(
                    &mut state,
                    &mut undo,
                    0,
                    &LegalAction::ActivateUnit {
                        unit_instance_id: UnitInstanceId::from(inst_id),
                        ability_index: ability_idx,
                    },
                    legal.epoch,
                )
                .is_err(),
                "{unit_id} in {phase:?}: direct ActivateUnit before payment must fail"
            );

            // Pay 2 influence
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PayHeroesAssaultInfluence,
                legal.epoch,
            )
            .unwrap();
            assert_eq!(state.players[0].influence_points, 0);
            assert!(state.combat.as_ref().unwrap().paid_heroes_assault_influence);

            // Double-pay rejected while credit is unconsumed (even with sufficient influence)
            state.players[0].influence_points = 2;
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                !legal
                    .actions
                    .iter()
                    .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)),
                "{unit_id} in {phase:?}: double-pay must not be offered"
            );
            assert!(
                apply_legal_action(
                    &mut state,
                    &mut undo,
                    0,
                    &LegalAction::PayHeroesAssaultInfluence,
                    legal.epoch,
                )
                .is_err(),
                "{unit_id} in {phase:?}: double-pay must fail on execution"
            );

            // Now ActivateUnit IS enumerated and succeeds, consuming the payment
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let activate = legal
                .actions
                .iter()
                .find(|a| {
                    matches!(
                        a,
                        LegalAction::ActivateUnit { unit_instance_id, ability_index }
                        if unit_instance_id.as_str() == inst_id && *ability_index == ability_idx
                    )
                })
                .unwrap_or_else(|| {
                    panic!("{unit_id} in {phase:?}: ability {ability_idx} should be enumerated after payment")
                })
                .clone();
            apply_legal_action(&mut state, &mut undo, 0, &activate, legal.epoch).unwrap();
            assert_eq!(state.players[0].units[0].state, UnitState::Spent);
            assert!(
                !state.combat.as_ref().unwrap().paid_heroes_assault_influence,
                "{unit_id} in {phase:?}: payment credit must be consumed on activation"
            );
        }
    }
}

#[test]
fn issue_1262_heroes_fortified_ranged_siege_not_offered_and_rejected() {
    let (mut state, mut undo) = setup_assault_combat_with_units(
        vec![crate::make_unit("unit_hw", UNIT_HERO_WHITE, 3, false)],
        4,
        CombatPhase::RangedSiege,
    );
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    // At a fortified site during RangedSiege, Hero (White) has only RangedAttack (blocked by fortification),
    // Attack (Attack phase), and Block (Block phase) — so no ability is playable right now.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)),
        "PayHeroesAssaultInfluence must not be offered when no Hero has a legal RangedSiege ability"
    );
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayHeroesAssaultInfluence,
            legal.epoch,
        )
        .is_err(),
        "PayHeroesAssaultInfluence must fail during fortified RangedSiege when no Hero ability is playable"
    );
}

#[test]
fn issue_1262_heroes_assault_eligibility_variants() {
    use mk_types::ids::UnitInstanceId;

    // 1. Cooperative assault (is_at_fortified_site: true, assault_origin: None, enemy_assignments: Some) -> gated
    {
        let mut coop = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        coop.round_phase = RoundPhase::PlayerTurns;
        coop.players[0].influence_points = 2;
        coop.players[0]
            .units
            .push(crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false));
        crate::combat::execute_enter_combat(
            &mut coop,
            0,
            &[
                EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
            ],
            true,
            None,
            Default::default(),
        )
        .unwrap();
        {
            let combat = coop.combat.as_mut().unwrap();
            let mut assignments = std::collections::BTreeMap::new();
            assignments.insert(coop.players[0].id.as_str().to_string(), vec!["enemy_0".to_string()]);
            assignments.insert(coop.players[1].id.as_str().to_string(), vec!["enemy_1".to_string()]);
            combat.enemy_assignments = Some(assignments);
            combat.combat_context = CombatContext::CooperativeAssault;
            combat.phase = CombatPhase::Block;
        }
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&coop, 0, &undo);
        assert!(legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(!legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ActivateUnit { .. })));
        assert!(apply_legal_action(
            &mut coop,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hb"),
                ability_index: 1,
            },
            legal.epoch,
        )
        .is_err());
        // Context-only CooperativeAssault check (is_at_fortified_site=false, assault_origin=None)
        let mut coop_context_only = coop.clone();
        {
            let combat = coop_context_only.combat.as_mut().unwrap();
            combat.is_at_fortified_site = false;
            combat.assault_origin = None;
            combat.combat_context = CombatContext::CooperativeAssault;
        }
        let mut coop_ctx_undo = UndoStack::new();
        let legal_ctx = enumerate_legal_actions_with_undo(&coop_context_only, 0, &coop_ctx_undo);
        assert!(legal_ctx
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(!legal_ctx
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ActivateUnit { .. })));
        assert!(apply_legal_action(
            &mut coop_context_only,
            &mut coop_ctx_undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hb"),
                ability_index: 1,
            },
            legal_ctx.epoch,
        )
        .is_err());
    }

    // 2. OtherPlayerKeep assault -> gated (combined and context-only)
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![crate::make_unit("unit_hr", UNIT_HERO_RED, 3, false)],
            2,
            CombatPhase::Attack,
        );
        state.combat.as_mut().unwrap().combat_context = CombatContext::OtherPlayerFortifiedSite;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hr"),
                ability_index: 0,
            },
            legal.epoch,
        )
        .is_err());

        // Context-only OtherPlayerKeep check (is_at_fortified_site=false, assault_origin=None)
        let mut ctx_only = state;
        {
            let combat = ctx_only.combat.as_mut().unwrap();
            combat.is_at_fortified_site = false;
            combat.assault_origin = None;
            combat.combat_context = CombatContext::OtherPlayerFortifiedSite;
        }
        let mut ctx_undo = UndoStack::new();
        let legal_ctx = enumerate_legal_actions_with_undo(&ctx_only, 0, &ctx_undo);
        assert!(legal_ctx
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(!legal_ctx
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ActivateUnit { .. })));
        assert!(apply_legal_action(
            &mut ctx_only,
            &mut ctx_undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hr"),
                ability_index: 0,
            },
            legal_ctx.epoch,
        )
        .is_err());
    }

    // 3. Non-assault combat (even against a fortified enemy when !is_at_fortified_site) -> free
    {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].influence_points = 0;
        state.players[0]
            .units
            .push(crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false));
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1))], // fortified enemy, non-assault combat
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayHeroesAssaultInfluence,
            legal.epoch,
        )
        .is_err());
        let act = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 1, .. }))
            .expect("Hero should activate freely outside assaults")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act, legal.epoch).unwrap();
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    }

    // 4. Non-combat turn -> Heroes activate non-combat abilities freely
    {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].influence_points = 0;
        state.players[0]
            .units
            .push(crate::make_unit("unit_hg", UNIT_HERO_GREEN, 3, false));
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let inf_act = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { ability_index: 2, .. }))
            .expect("Non-combat Hero Influence ability should be free outside combat")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &inf_act, legal.epoch).unwrap();
        assert_eq!(state.players[0].influence_points, 5);
    }

    // 5. units_allowed = false -> PayHeroesAssaultInfluence not offered & rejected
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false)],
            2,
            CombatPhase::Block,
        );
        state.combat.as_mut().unwrap().units_allowed = false;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayHeroesAssaultInfluence,
            legal.epoch,
        )
        .is_err());
    }

    // 6. Assigning damage to a Hero during assault does NOT require paying assault influence
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false)],
            0,
            CombatPhase::AssignDamage,
        );
        // Use Ironclads (Brutal 4 -> 8 damage > Hero Blue armor 4) so unit is wounded.
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 1))],
            true,
            None,
            Default::default(),
        )
        .unwrap();
        {
            let combat = state.combat.as_mut().unwrap();
            combat.assault_origin = state.players[0].position;
            combat.phase = CombatPhase::AssignDamage;
        }
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        let assign = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::AssignDamageToUnit { unit_instance_id, .. }
                    if unit_instance_id.as_str() == "unit_hb"
                )
            })
            .expect("Heroes should absorb damage in assault without paying activation influence")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &assign, legal.epoch).unwrap();
        assert!(state.players[0].units[0].wounded);
    }
}

#[test]
fn issue_1262_multiple_heroes_and_payment_lifetime_across_actions() {
    use mk_types::ids::UnitInstanceId;

    // 1. Two Heroes with 4 influence: pay -> activate hero 1 -> credit consumed, hero 2 blocked -> pay again -> activate hero 2
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![
                crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false),
                crate::make_unit("unit_hr", UNIT_HERO_RED, 3, false),
            ],
            4,
            CombatPhase::Block,
        );

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();

        // Activate hero_blue (ability 1: Block 5)
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let act_blue = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 } if unit_instance_id.as_str() == "unit_hb"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act_blue, legal.epoch).unwrap();
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        // hero_red must now be blocked again
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_hr")));
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hr"),
                ability_index: 1,
            },
            legal.epoch,
        )
        .is_err());

        // Second payment unlocks hero_red
        assert!(legal.actions.iter().any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let act_red = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 } if unit_instance_id.as_str() == "unit_hr"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act_red, legal.epoch).unwrap();
        assert_eq!(state.players[0].influence_points, 0);
        assert_eq!(state.players[0].combat_accumulator.block, 10);
    }

    // 2. Two Heroes with only 2 influence: after activating hero 1, hero 2 blocked and PayHeroes not offered
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![
                crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false),
                crate::make_unit("unit_hr", UNIT_HERO_RED, 3, false),
            ],
            2,
            CombatPhase::Block,
        );
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let act_blue = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 } if unit_instance_id.as_str() == "unit_hb"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act_blue, legal.epoch).unwrap();

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_hr")));
    }

    // 3. Re-readied Hero in same assault requires a fresh 2 influence payment
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false)],
            4,
            CombatPhase::Block,
        );
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let act = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 } if unit_instance_id.as_str() == "unit_hb"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act, legal.epoch).unwrap();

        // Simulate re-readying the Hero within the same assault
        state.players[0].units[0].state = UnitState::Ready;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal.actions.iter().any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_hb")));
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hb"),
                ability_index: 1,
            },
            legal.epoch,
        )
        .is_err());
    }

    // 4. Unrelated unit activation (Peasants) does NOT consume payment; unused payment persists across EndCombatPhase; new combat starts unpaid
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![
                crate::make_unit("unit_peas", UNIT_PEASANTS, 1, false),
                crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false),
            ],
            2,
            CombatPhase::Block,
        );
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();

        // Activate Peasants (unrelated unit) — must NOT consume Heroes payment
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let act_peas = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 } if unit_instance_id.as_str() == "unit_peas"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act_peas, legal.epoch).unwrap();
        assert!(state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        // Block all damage with Peasants + bonus block so advancing Block -> AssignDamage -> Attack
        // leaves no unblocked damage and advances cleanly into Attack phase.
        state.players[0].combat_accumulator.block = 4;
        state.players[0].combat_accumulator.block_elements.physical = 4;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let declare_blk = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::DeclareBlock { .. }))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &declare_blk, legal.epoch).unwrap();

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let end_block = legal.actions.iter().find(|a| matches!(a, LegalAction::EndCombatPhase)).unwrap().clone();
        apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let end_assign = legal.actions.iter().find(|a| matches!(a, LegalAction::EndCombatPhase)).unwrap().clone();
        apply_legal_action(&mut state, &mut undo, 0, &end_assign, legal.epoch).unwrap();
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
        assert!(
            state.combat.as_ref().unwrap().paid_heroes_assault_influence,
            "Unused payment persists within the same assault across phase advance"
        );

        // Now activate Hero in Attack phase — consumes payment
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let act_hero = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 0 } if unit_instance_id.as_str() == "unit_hb"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act_hero, legal.epoch).unwrap();
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);
    }

    // 5. Ending an assault with an UNUSED Heroes credit must NOT leak into the next assault
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false)],
            4,
            CombatPhase::Attack,
        );
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();
        assert!(state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        // End assault without activating the Hero
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let end_attack = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::EndCombatPhase))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &end_attack, legal.epoch).unwrap();
        assert!(state.combat.is_none());

        // Start a fresh fortified assault: credit must be false and Hero must be gated
        let origin = state.players[0].position.unwrap();
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
            true,
            None,
            Default::default(),
        )
        .unwrap();
        {
            let combat = state.combat.as_mut().unwrap();
            combat.assault_origin = Some(origin);
            combat.phase = CombatPhase::Block;
        }
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayHeroesAssaultInfluence)));
        assert!(!legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_hb")));
    }

    // 6. Out-of-phase Heroes slot during Block is rejected without spending unit or credit
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false)],
            2,
            CombatPhase::Block,
        );
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();

        // Direct ActivateUnit with ability_index 0 (Melee Attack) during Block must fail
        // without pushing an undo snapshot, without spending Hero, and without consuming credit.
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hb"),
                ability_index: 0,
            },
            legal.epoch,
        )
        .is_err());
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
        assert!(state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        // Undoing once from here must roll back the payment itself (no extra undo entry pushed by rejected ActivateUnit)
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
        assert_eq!(state.players[0].influence_points, 2);
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        // Re-pay and activate the legal Block slot (ability_index 1) -> succeeds and consumes credit
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hb"),
                ability_index: 1,
            },
            legal.epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);
    }
}

#[test]
fn issue_1262_thugs_damage_payment_before_after_unrelated_and_multiple_thugs() {
    use mk_data::units::UNIT_THUGS;
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].influence_points = 4;
    state.players[0]
        .units
        .push(crate::make_unit("unit_thug_1", UNIT_THUGS, 1, false));
    state.players[0]
        .units
        .push(crate::make_unit("unit_thug_2", UNIT_THUGS, 1, false));
    state.players[0]
        .units
        .push(crate::make_unit("unit_peas", UNIT_PEASANTS, 1, false));

    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 2)),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    // Before payment: Thugs excluded from AssignDamageToUnit; Peasants IS eligible
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
        if unit_instance_id.as_str() == "unit_thug_1" || unit_instance_id.as_str() == "unit_thug_2"
    )));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
        if unit_instance_id.as_str() == "unit_peas"
    )));
    // PayThugsDamageInfluence offered ONLY for Thugs, NOT Peasants
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PayThugsDamageInfluence { unit_instance_id }
        if unit_instance_id.as_str() == "unit_thug_1"
    )));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PayThugsDamageInfluence { unit_instance_id }
        if unit_instance_id.as_str() == "unit_thug_2"
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PayThugsDamageInfluence { unit_instance_id }
        if unit_instance_id.as_str() == "unit_peas"
    )));

    // Direct execution of AssignDamageToUnit on unpaid Thugs and PayThugsDamageInfluence on Peasants both fail
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from("unit_thug_1"),
        },
        legal.epoch,
    )
    .is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from("unit_peas"),
        },
        legal.epoch,
    )
    .is_err());

    // Pay for thug_1 -> unlocks ONLY thug_1, NOT thug_2
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from("unit_thug_1"),
        },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 2);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
        if unit_instance_id.as_str() == "unit_thug_1"
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
        if unit_instance_id.as_str() == "unit_thug_2"
    )));
    // Double-pay for thug_1 rejected
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PayThugsDamageInfluence { unit_instance_id }
        if unit_instance_id.as_str() == "unit_thug_1"
    )));
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from("unit_thug_1"),
        },
        legal.epoch,
    )
    .is_err());
    // Direct assignment to unpaid thug_2 still fails
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from("unit_thug_2"),
        },
        legal.epoch,
    )
    .is_err());

    // Assign enemy 0 (Ironclads Brutal 8) to paid thug_1 (armor 5) -> wounds thug_1, leaves 3 carryover
    let assign_thug_1 = legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
            if unit_instance_id.as_str() == "unit_thug_1"
        ))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &assign_thug_1, legal.epoch).unwrap();
    assert!(state.players[0].units[0].wounded);

    // Unrelated unit (Peasants, armor 3) absorbs remaining 3 carryover of enemy 0 without any extra payment
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let assign_peas = legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
            if unit_instance_id.as_str() == "unit_peas"
        ))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &assign_peas, legal.epoch).unwrap();
    assert!(state.players[0].units[2].wounded);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
}

#[test]
fn issue_1262_thugs_payment_edge_cases_rejected() {
    use mk_data::units::UNIT_THUGS;
    use mk_types::ids::UnitInstanceId;

    // 1. Non-AssignDamage phase -> not offered & rejected
    {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].influence_points = 2;
        state.players[0]
            .units
            .push(crate::make_unit("unit_thug", UNIT_THUGS, 1, false));
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PayThugsDamageInfluence { .. })));
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayThugsDamageInfluence {
                unit_instance_id: UnitInstanceId::from("unit_thug"),
            },
            legal.epoch,
        )
        .is_err());
    }

    // 2. Wounded Thugs, units_allowed = false, and Assassination-only enemy -> not offered & rejected
    for case in ["wounded", "units_disallowed", "assassination"] {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].influence_points = 2;
        let mut thug = crate::make_unit("unit_thug", UNIT_THUGS, 1, false);
        if case == "wounded" {
            thug.wounded = true;
        }
        state.players[0].units.push(thug);
        let token = if case == "assassination" {
            format_enemy_token_id(ENEMY_ORC_TRACKER, 1)
        } else {
            format_enemy_token_id(ENEMY_PROWLERS, 1)
        };
        let options = crate::combat::EnterCombatOptions {
            units_allowed: case != "units_disallowed",
            ..Default::default()
        };
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(token)],
            false,
            None,
            options,
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::PayThugsDamageInfluence { .. })),
            "{case}: PayThugsDamageInfluence must not be offered"
        );
        assert!(
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PayThugsDamageInfluence {
                    unit_instance_id: UnitInstanceId::from("unit_thug"),
                },
                legal.epoch,
            )
            .is_err(),
            "{case}: PayThugsDamageInfluence must fail on execution"
        );
    }
}

#[test]
fn issue_1262_thugs_cooperative_multiplayer_player_isolation() {
    use mk_data::units::UNIT_THUGS;
    use mk_types::ids::UnitInstanceId;

    // Test both colliding instance IDs ("unit_thug" on both players) and non-assignee rejection
    let shared_inst_id = "unit_thug";
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].influence_points = 2;
    state.players[1].influence_points = 2;
    state.players[0]
        .units
        .push(crate::make_unit(shared_inst_id, UNIT_THUGS, 1, false));
    state.players[1]
        .units
        .push(crate::make_unit(shared_inst_id, UNIT_THUGS, 1, false));
    state.players[1]
        .units
        .push(crate::make_unit("unit_p1_only_thug", UNIT_THUGS, 1, false));

    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 2)),
        ],
        true,
        None,
        Default::default(),
    )
    .unwrap();
    {
        let combat = state.combat.as_mut().unwrap();
        let mut assignments = std::collections::BTreeMap::new();
        assignments.insert(state.players[0].id.as_str().to_string(), vec!["enemy_0".to_string()]);
        assignments.insert(state.players[1].id.as_str().to_string(), vec!["enemy_1".to_string()]);
        combat.enemy_assignments = Some(assignments);
        combat.cooperative_participants = vec![
            state.players[0].id.clone(),
            state.players[1].id.clone(),
        ];
        combat.active_cooperative_participant_idx = Some(0);
        combat.combat_context = CombatContext::CooperativeAssault;
        combat.phase = CombatPhase::AssignDamage;
    }

    let mut undo = UndoStack::new();

    // Player 0 is the current cooperative damage assignee; Player 1 cannot act yet
    let p0_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(p1_legal.actions.is_empty(), "Non-assignee player 1 has no actions yet");
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from("unit_p1_only_thug"),
        },
        p0_legal.epoch,
    )
    .is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from(shared_inst_id),
        },
        p0_legal.epoch,
    )
    .is_err());

    // Player 0 pays for their "unit_thug" and assigns enemy_0 to it
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from(shared_inst_id),
        },
        p0_legal.epoch,
    )
    .unwrap();
    let p0_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let p0_assign = p0_legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id }
            if unit_instance_id.as_str() == shared_inst_id
        ))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &p0_assign, p0_legal.epoch).unwrap();
    // Ironclads (Brutal 8) vs Thugs (armor 5) leaves 3 carryover; Player 0 finishes assigning it to Hero.
    let p0_carryover_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        p0_carryover_legal.epoch,
    )
    .unwrap();

    // Advance sequential cooperative combat cursor to Player 1.
    // Even though Player 0 paid for "unit_thug", Player 1's "unit_thug" MUST still be unpaid & blocked!
    state
        .combat
        .as_mut()
        .unwrap()
        .active_cooperative_participant_idx = Some(1);
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(!p1_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. }
        if unit_instance_id.as_str() == shared_inst_id
    )));
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(shared_inst_id),
        },
        p1_legal.epoch,
    )
    .is_err());

    // Player 1 pays 2 influence for their own "unit_thug" and assigns damage
    assert!(p1_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PayThugsDamageInfluence { unit_instance_id }
        if unit_instance_id.as_str() == shared_inst_id
    )));
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PayThugsDamageInfluence {
            unit_instance_id: UnitInstanceId::from(shared_inst_id),
        },
        p1_legal.epoch,
    )
    .unwrap();
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let p1_assign = p1_legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::AssignDamageToUnit { enemy_index: 1, attack_index: 0, unit_instance_id }
            if unit_instance_id.as_str() == shared_inst_id
        ))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 1, &p1_assign, p1_legal.epoch).unwrap();
    assert!(state.players[1].units[0].wounded);
    assert_eq!(state.players[1].influence_points, 0);
}

#[test]
fn issue_1262_undo_parity_for_heroes_and_thugs_and_rejected_actions() {
    use mk_data::units::UNIT_THUGS;
    use mk_types::ids::UnitInstanceId;

    // 1. Heroes undo parity & rejected action leaves undo stack clean
    {
        let (mut state, mut undo) = setup_assault_combat_with_units(
            vec![crate::make_unit("unit_hb", UNIT_HERO_BLUE, 3, false)],
            2,
            CombatPhase::Block,
        );
        let epoch = state.action_epoch;
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from("unit_hb"),
                ability_index: 1,
            },
            epoch,
        )
        .is_err());
        assert!(!undo.can_undo(), "Rejected ActivateUnit must not push onto undo stack");

        // Pay Heroes -> Undo restores influence & re-locks Hero
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, epoch).unwrap();
        assert!(undo.can_undo());
        assert_eq!(state.players[0].influence_points, 0);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
        assert_eq!(state.players[0].influence_points, 2);
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        // Pay Heroes -> Activate Hero -> Undo restores Ready Hero & paid=true -> Undo restores influence & paid=false
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PayHeroesAssaultInfluence, legal.epoch).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let act = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 } if unit_instance_id.as_str() == "unit_hb"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &act, legal.epoch).unwrap();
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
        assert!(state.combat.as_ref().unwrap().paid_heroes_assault_influence);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
        assert_eq!(state.players[0].influence_points, 2);
        assert!(!state.combat.as_ref().unwrap().paid_heroes_assault_influence);
    }

    // 2. Thugs undo parity & rejected action leaves undo stack clean
    {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].influence_points = 2;
        state.players[0]
            .units
            .push(crate::make_unit("unit_thug", UNIT_THUGS, 1, false));
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from("unit_thug"),
            },
            epoch,
        )
        .is_err());
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayThugsDamageInfluence {
                unit_instance_id: UnitInstanceId::from("nonexistent"),
            },
            epoch,
        )
        .is_err());
        assert!(!undo.can_undo(), "Rejected Thugs actions must not push onto undo stack");

        // Pay Thugs -> Undo restores influence & re-locks
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayThugsDamageInfluence {
                unit_instance_id: UnitInstanceId::from("unit_thug"),
            },
            epoch,
        )
        .unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
        assert_eq!(state.players[0].influence_points, 2);
        assert!(!state
            .combat
            .as_ref()
            .unwrap()
            .has_paid_thugs_damage_influence(&state.players[0].id, &UnitInstanceId::from("unit_thug")));

        // Pay Thugs -> Assign Damage -> Undo restores unwounded Thugs while keeping payment -> Undo restores influence & removes payment
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayThugsDamageInfluence {
                unit_instance_id: UnitInstanceId::from("unit_thug"),
            },
            legal.epoch,
        )
        .unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let assign = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::AssignDamageToUnit { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_thug"))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &assign, legal.epoch).unwrap();
        assert!(state.players[0].units[0].wounded);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
        assert!(!state.players[0].units[0].wounded);
        assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
        assert!(state
            .combat
            .as_ref()
            .unwrap()
            .has_paid_thugs_damage_influence(&state.players[0].id, &UnitInstanceId::from("unit_thug")));

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
        assert_eq!(state.players[0].influence_points, 2);
        assert!(!state
            .combat
            .as_ref()
            .unwrap()
            .has_paid_thugs_damage_influence(&state.players[0].id, &UnitInstanceId::from("unit_thug")));
    }
}

#[test]
fn issue_1262_block_to_assign_damage_enters_interactive_for_payable_thugs() {
    use mk_data::units::UNIT_THUGS;
    use mk_types::ids::UnitInstanceId;

    // 1. With 2 influence and only Thugs, EndCombatPhase (Block -> AssignDamage)
    // must enter interactive AssignDamage rather than auto-assigning to Hero.
    {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].influence_points = 2;
        state.players[0]
            .units
            .push(crate::make_unit("unit_thug", UNIT_THUGS, 1, false));
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let end_block = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::EndCombatPhase))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
        assert!(
            !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
            "Must NOT auto-assign damage to Hero when player can pay for Thugs"
        );

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PayThugsDamageInfluence {
                unit_instance_id: UnitInstanceId::from("unit_thug"),
            },
            legal.epoch,
        )
        .unwrap();

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let assign = legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::AssignDamageToUnit { unit_instance_id, .. }
                if unit_instance_id.as_str() == "unit_thug"
            ))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &assign, legal.epoch).unwrap();
        assert!(state.players[0].units[0].wounded);
    }

    // 2. With 0 influence and only unpaid Thugs, EndCombatPhase auto-assigns to Hero.
    {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].influence_points = 0;
        state.players[0]
            .units
            .push(crate::make_unit("unit_thug", UNIT_THUGS, 1, false));
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_IRONCLADS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let end_block = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::EndCombatPhase))
            .unwrap()
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &end_block, legal.epoch).unwrap();

        assert!(
            state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
            "Unpayable Thugs should allow auto-assigning damage to Hero"
        );
        assert!(!state.players[0].units[0].wounded);
    }
}

// =========================================================================
// Regression tests: CAND-K4, CAND-K5, CAND-K6
// =========================================================================

#[test]
fn coordinated_fire_allowed_in_attack_phase_and_boosts_other_unit() {
    const SHOCKTROOPS_ID: &str = "unit_st";
    const PEASANTS_ID: &str = "unit_peasants";
    const COORDINATED_FIRE_ABILITY: usize = 0;
    const PEASANTS_ATTACK_ABILITY: usize = 0;

    let (mut state, mut undo) =
        setup_select_enemy_combat(UNIT_SHOCKTROOPS, SHOCKTROOPS_ID, &[ENEMY_PROWLERS]);
    state.players[0]
        .units
        .push(make_ready_unit(UNIT_PEASANTS, PEASANTS_ID));

    // Block phase: CoordinatedFire must NOT be allowed
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let legal_block = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_block.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: COORDINATED_FIRE_ABILITY }
            if unit_instance_id.as_str() == SHOCKTROOPS_ID
        )),
        "CoordinatedFire must NOT be allowed in Block phase"
    );

    // Attack phase: CoordinatedFire MUST be allowed (Ranged Attacks are usable in Attack phase)
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let legal_atk = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let fire_action = legal_atk
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: COORDINATED_FIRE_ABILITY }
            if unit_instance_id.as_str() == SHOCKTROOPS_ID
        ))
        .expect("CoordinatedFire must be enumerated in Attack phase")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &fire_action, legal_atk.epoch).unwrap();

    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged_elements.physical,
        1
    );

    // Peasants melee Attack 2 should receive +1 CoordinatedFire bonus -> 3
    activate_unit_ability(&mut state, &mut undo, 0, PEASANTS_ID, PEASANTS_ATTACK_ABILITY);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal, 3,
        "Peasants Attack 2 should gain +1 from CoordinatedFire activated in Attack phase"
    );
}

#[test]
fn heroes_influence_grants_reputation_only_during_interaction_with_bounds_and_events() {
    use mk_data::units::UNIT_HEROES;
    use mk_types::events::GameEvent;

    const HERO_UNIT_ID: &str = "unit_hero";
    const HERO_INFLUENCE_ABILITY: usize = 2;

    for hero_unit in [
        UNIT_HERO_BLUE,
        UNIT_HERO_RED,
        UNIT_HERO_GREEN,
        UNIT_HERO_WHITE,
        UNIT_HEROES,
    ] {
        // 1. During interaction (IS_INTERACTING set): Influence +5 AND Reputation +1 + event.
        {
            let (mut state, mut undo) = setup_complex_unit(hero_unit, HERO_UNIT_ID);
            state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
            state.players[0].reputation = 0;
            state.players[0].influence_points = 0;

            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let action = legal
                .actions
                .iter()
                .find(|a| matches!(
                    a,
                    LegalAction::ActivateUnit { unit_instance_id, ability_index: HERO_INFLUENCE_ABILITY }
                    if unit_instance_id.as_str() == HERO_UNIT_ID
                ))
                .expect("Heroes Influence ability should be enumerated")
                .clone();
            let res = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

            assert_eq!(state.players[0].influence_points, 5, "{hero_unit}: expected +5 influence");
            assert_eq!(
                state.players[0].reputation, 1,
                "{hero_unit}: expected +1 reputation during interaction"
            );
            assert!(
                res.events.iter().any(|e| matches!(
                    e,
                    GameEvent::ReputationChanged { old_value: 0, new_value: 1, .. }
                )),
                "{hero_unit}: expected ReputationChanged(0 -> 1) event, got {:?}",
                res.events
            );

            // Undo must restore both influence and reputation cleanly.
            let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                legal_after.actions.iter().any(|a| matches!(a, LegalAction::Undo)),
                "{hero_unit}: expected Undo to be available after activating Heroes Influence"
            );
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal_after.epoch)
                .unwrap();
            assert_eq!(state.players[0].reputation, 0, "{hero_unit}: Undo should restore reputation");
            assert_eq!(
                state.players[0].influence_points, 0,
                "{hero_unit}: Undo should restore influence"
            );
        }

        // 2. Outside interaction (IS_INTERACTING NOT set): Influence +5, Reputation unchanged, no event.
        {
            let (mut state, mut undo) = setup_complex_unit(hero_unit, HERO_UNIT_ID);
            state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);
            state.players[0].reputation = 0;
            state.players[0].influence_points = 0;

            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let action = legal
                .actions
                .iter()
                .find(|a| matches!(
                    a,
                    LegalAction::ActivateUnit { unit_instance_id, ability_index: HERO_INFLUENCE_ABILITY }
                    if unit_instance_id.as_str() == HERO_UNIT_ID
                ))
                .expect("Heroes Influence ability should be enumerated outside interaction")
                .clone();
            let res = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

            assert_eq!(state.players[0].influence_points, 5, "{hero_unit}: expected +5 influence");
            assert_eq!(
                state.players[0].reputation, 0,
                "{hero_unit}: must NOT grant reputation outside interaction"
            );
            assert!(
                !res.events
                    .iter()
                    .any(|e| matches!(e, GameEvent::ReputationChanged { .. })),
                "{hero_unit}: must NOT emit ReputationChanged outside interaction"
            );
        }

        // 3. During interaction at max reputation (+7): clamped at 7, no ReputationChanged event.
        {
            let (mut state, mut undo) = setup_complex_unit(hero_unit, HERO_UNIT_ID);
            state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
            state.players[0].reputation = 7;
            state.players[0].influence_points = 0;

            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let action = legal
                .actions
                .iter()
                .find(|a| matches!(
                    a,
                    LegalAction::ActivateUnit { unit_instance_id, ability_index: HERO_INFLUENCE_ABILITY }
                    if unit_instance_id.as_str() == HERO_UNIT_ID
                ))
                .unwrap()
                .clone();
            let res = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

            assert_eq!(state.players[0].influence_points, 5);
            assert_eq!(state.players[0].reputation, 7, "{hero_unit}: reputation must clamp at +7");
            assert!(
                !res.events
                    .iter()
                    .any(|e| matches!(e, GameEvent::ReputationChanged { .. })),
                "{hero_unit}: must NOT emit ReputationChanged when already at max reputation"
            );
        }
    }
}

#[test]
fn altem_mages_coldfire_phase_gating_and_choice_filtering() {
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    const ALTEM_ID: &str = "unit_am";
    const COLDFIRE_ABILITY: usize = 1;

    // 1. RangedSiege WITHOUT AddSiegeToAttacks: ability must NOT be enumerated or accepted.
    {
        let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::RangedSiege);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: COLDFIRE_ABILITY }
                if unit_instance_id.as_str() == ALTEM_ID
            )),
            "AltemMagesColdFire must NOT be enumerated in RangedSiege without AddSiegeToAttacks"
        );
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from(ALTEM_ID),
                ability_index: COLDFIRE_ABILITY,
            },
            legal.epoch,
        );
        assert!(
            err.is_err(),
            "AltemMagesColdFire must be rejected in RangedSiege without AddSiegeToAttacks"
        );
    }

    // 2. RangedSiege WITH AddSiegeToAttacks: ability IS enumerated, ONLY Attack options allowed,
    //    Block options rejected, and Attack mirrors into ColdFire Siege.
    {
        let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::RangedSiege);
        state.players[0].pure_mana.clear();
        state.players[0].crystals = mk_types::state::Crystals::default();
        state.source.dice.clear();
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("add_siege_test"),
            source: ModifierSource::Card {
                card_id: CardId::from(UNIT_ALTEM_MAGES),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::AddSiegeToAttacks,
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let activate = legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: COLDFIRE_ABILITY }
                if unit_instance_id.as_str() == ALTEM_ID
            ))
            .expect("AltemMagesColdFire should be enumerated in RangedSiege with AddSiegeToAttacks")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &activate, legal.epoch).unwrap();

        let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal2
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 })),
            "GainColdFireAttack (index 0) should be allowed in RangedSiege with AddSiegeToAttacks"
        );
        assert!(
            !legal2
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 })),
            "GainColdFireBlock (index 1) must NOT be enumerated in RangedSiege"
        );
        assert!(
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 1 },
                legal2.epoch,
            )
            .is_err(),
            "GainColdFireBlock (index 1) must be rejected in RangedSiege"
        );

        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            legal2.epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].combat_accumulator.attack.siege, 5);
        assert_eq!(
            state.players[0].combat_accumulator.attack.siege_elements.cold_fire,
            5
        );
    }

    // 3. Block phase: ONLY GainColdFireBlock choices allowed; GainColdFireAttack rejected (no smuggle).
    {
        let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Block);
        state.players[0].pure_mana.clear();
        state.players[0].crystals = mk_types::state::Crystals::default();
        state.source.dice.clear();
        push_mana_token(&mut state, 0, ManaColor::Blue);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let activate = legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: COLDFIRE_ABILITY }
                if unit_instance_id.as_str() == ALTEM_ID
            ))
            .expect("AltemMagesColdFire should be enumerated in Block phase")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &activate, legal.epoch).unwrap();

        let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
        // Options are: 0=FreeAtk, 1=FreeBlk, 2=BlueAtk, 3=BlueBlk -> only 1 and 3 allowed
        assert!(
            !legal2.actions.iter().any(|a| matches!(
                a,
                LegalAction::ResolveChoice { choice_index: 0 | 2 }
            )),
            "GainColdFireAttack options must NOT be enumerated in Block phase"
        );
        assert!(
            legal2
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 1 }))
                && legal2
                    .actions
                    .iter()
                    .any(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 3 })),
            "GainColdFireBlock options (1, 3) should be enumerated in Block phase"
        );
        assert!(
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
                legal2.epoch,
            )
            .is_err(),
            "GainColdFireAttack must be rejected in Block phase"
        );
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);

        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 1 },
            legal2.epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].combat_accumulator.block, 5);
        assert_eq!(
            state.players[0].combat_accumulator.block_elements.cold_fire,
            5
        );
    }

    // 4. Attack phase: ONLY GainColdFireAttack choices allowed; GainColdFireBlock rejected.
    {
        let (mut state, mut undo) = setup_altem_mages_combat(CombatPhase::Attack);
        state.players[0].pure_mana.clear();
        state.players[0].crystals = mk_types::state::Crystals::default();
        state.source.dice.clear();
        push_mana_token(&mut state, 0, ManaColor::Red);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let activate = legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: COLDFIRE_ABILITY }
                if unit_instance_id.as_str() == ALTEM_ID
            ))
            .expect("AltemMagesColdFire should be enumerated in Attack phase")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &activate, legal.epoch).unwrap();

        let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
        // Options are: 0=FreeAtk, 1=FreeBlk, 2=RedAtk, 3=RedBlk -> only 0 and 2 allowed
        assert!(
            !legal2.actions.iter().any(|a| matches!(
                a,
                LegalAction::ResolveChoice { choice_index: 1 | 3 }
            )),
            "GainColdFireBlock options must NOT be enumerated in Attack phase"
        );
        assert!(
            legal2
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 }))
                && legal2
                    .actions
                    .iter()
                    .any(|a| matches!(a, LegalAction::ResolveChoice { choice_index: 2 })),
            "GainColdFireAttack options (0, 2) should be enumerated in Attack phase"
        );
        assert!(
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 1 },
                legal2.epoch,
            )
            .is_err(),
            "GainColdFireBlock must be rejected in Attack phase"
        );
        assert_eq!(state.players[0].combat_accumulator.block, 0);

        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            legal2.epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
        assert_eq!(
            state.players[0].combat_accumulator.attack.normal_elements.cold_fire,
            5
        );
    }
}

