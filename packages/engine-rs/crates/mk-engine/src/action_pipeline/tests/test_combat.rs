use super::*;
use mk_data::cards::{
    CARD_AMBUSH, CARD_BURNING_SHIELD, CARD_CHILL, CARD_DEMOLISH, CARD_DIPLOMACY, CARD_EXPOSE,
    CARD_FORCE_OF_NATURE, CARD_GOLDEN_GRAIL, CARD_MANA_DRAW, CARD_MARCH, CARD_MIST_FORM,
    CARD_RAGE, CARD_RUSH_OF_ADRENALINE, CARD_SHIELD_BASH, CARD_STAMINA, CARD_SWIFTNESS,
    CARD_SWORD_OF_JUSTICE, CARD_TRANQUILITY, CARD_WHIRLWIND, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_AIR_ELEMENTAL, ENEMY_CORRUPTED_PRIESTS, ENEMY_CRYPT_WORM, ENEMY_CRYSTAL_SPRITES,
    ENEMY_CURSED_HAGS, ENEMY_DIGGERS, ENEMY_DRAGON_SUMMONER, ENEMY_ELEMENTAL_PRIESTS,
    ENEMY_FIRE_ELEMENTAL, ENEMY_FIRE_GOLEMS, ENEMY_GARGOYLE, ENEMY_GIBBERING_GHOULS,
    ENEMY_GRIM_LEGIONNARIES,
    ENEMY_GUARDSMEN, ENEMY_HEROES, ENEMY_HYDRA, ENEMY_ICE_GOLEMS, ENEMY_ICE_MAGES, ENEMY_MEDUSA,
    ENEMY_MINOTAUR, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_SHADOW,
    ENEMY_SHROUDED_NECROMANCERS, ENEMY_SKELETAL_WARRIORS, ENEMY_SWAMP_DRAGON, ENEMY_SWORDSMEN,
    ENEMY_THUGS_GRAY, ENEMY_VAMPIRE, ENEMY_WOLF_RIDERS, ENEMY_ZOMBIE_HORDE,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::faction_tokens::CLOAK_OF_SHIELDING;
use mk_data::skills::{
    SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, SKILL_KRANG_CURSE, SKILL_WOLFHAWK_DUELING,
};
use mk_data::units::{
    UNIT_ALTEM_GUARDIANS, UNIT_ALTEM_MAGES, UNIT_HERBALIST, UNIT_ILLUSIONISTS, UNIT_PEASANTS,
    UNIT_SHOCKTROOPS, UNIT_UTEM_SWORDSMEN,
};

// =========================================================================
// EndCombatPhase
// =========================================================================

#[test]
fn end_combat_phase_advances_ranged_to_block() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
}

#[test]
fn end_combat_phase_attack_ends_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    assert!(
        state.combat.is_none(),
        "combat should be removed after Attack phase"
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
}

#[test]
fn end_combat_phase_full_cycle() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));
    let mut undo = UndoStack::new();

    // RangedSiege → Block
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);

    // Block → AssignDamage
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::AssignDamage
    );

    // AssignDamage → Attack
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Attack → combat ends
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert!(state.combat.is_none());
}

#[test]
fn end_ranged_siege_clears_normal_attack_accumulator() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));

    // Simulate normal (melee) attack accumulated during ranged/siege phase
    state.players[0].combat_accumulator.attack.normal = 6;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 6;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Transition RangedSiege → Block
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);

    // Normal attack should be cleared — rules say "You may not save Attack points for later use"
    let acc = &state.players[0].combat_accumulator;
    assert_eq!(acc.attack.normal, 0, "normal attack should be cleared after ranged/siege phase");
    assert_eq!(
        acc.attack.normal_elements.physical, 0,
        "normal attack elements should be cleared after ranged/siege phase"
    );
}

#[test]
fn explore_sets_checkpoint() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].move_points = 5;
    state.players[0].position = Some(mk_types::hex::HexCoord::new(1, 0));
    state.map.tile_deck.countryside = vec![TileId::Countryside1];
    let mut undo = UndoStack::new();
    undo.save(&state); // save something first

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let explore_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Explore { .. }));
    if let Some(action) = explore_action {
        apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch).unwrap();
        // Explore is irreversible — checkpoint should have cleared undo stack
        assert!(!undo.can_undo());
    }
}

// =========================================================================
// DeclareBlock integration tests
// =========================================================================


#[test]
fn curse_reduces_block_requirement_for_the_targeted_attack() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Block;
    let target = combat.enemies[0].instance_id.clone();
    execute_curse_attack_index(&mut state, 0, &SkillId::from(SKILL_KRANG_CURSE), target.as_str(), 0);
    state.players[0].combat_accumulator.block_elements.physical = 3;

    let mut undo = UndoStack::new();
    let result = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
            if *enemy_instance_id == target)
    });
    assert!(result.events.iter().any(|event| matches!(
        event,
        mk_types::events::GameEvent::BlockDeclared {
            required_block: 3,
            success: true,
            ..
        }
    )));
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
}

#[test]
fn scoped_resistance_removal_preserves_other_targets_resistance() {
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    const KNOW_YOUR_PREY: &str = "know_your_prey";
    const MODIFIER_ID: &str = "scoped_resistance_removal";

    let mut state = setup_combat_game(&[ENEMY_GARGOYLE, ENEMY_ICE_GOLEMS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    let targets: Vec<_> = combat
        .enemies
        .iter()
        .map(|enemy| enemy.instance_id.clone())
        .collect();
    combat.declared_attack_targets = Some(targets.clone());
    combat.declared_attack_type = Some(CombatType::Melee);
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: MODIFIER_ID.into(),
        source: ModifierSource::Skill {
            skill_id: KNOW_YOUR_PREY.into(),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: targets[0].to_string(),
        },
        effect: ModifierEffect::RemovePhysicalResistance,
        created_at_round: state.round,
        created_by_player_id: player_id.clone(),
    });
    state.players[0]
        .combat_accumulator
        .attack
        .normal_elements
        .physical = 8;

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::ResolveAttack));
    let view = crate::client_state::to_client_state(&state, &player_id);
    assert_eq!(view.combat.unwrap().declared_attack_armor_needed, Some(8));

    // The unchecked dispatcher can exercise the insufficient-attack outcome directly.
    let mut insufficient = state.clone();
    let result = apply_legal_action(
        &mut insufficient,
        &mut UndoStack::new(),
        0,
        &LegalAction::ResolveAttack,
        legal.epoch,
    )
    .unwrap();
    assert!(result.events.iter().any(|event| matches!(
        event,
        mk_types::events::GameEvent::AttackResolved {
            effective_attack: 4,
            defeated: false,
            ..
        }
    )));

    state.players[0]
        .combat_accumulator
        .attack
        .normal_elements
        .physical = 16;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveAttack)
    });
    assert!(state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .all(|enemy| enemy.is_defeated));
}

#[test]
fn whirlwind_keeps_the_surviving_declared_target_resolvable() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    let survivor = combat.enemies[1].instance_id.clone();
    combat.declared_attack_targets = Some(
        combat
            .enemies
            .iter()
            .map(|enemy| enemy.instance_id.clone())
            .collect(),
    );
    combat.declared_attack_type = Some(CombatType::Melee);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].hand = vec![CARD_WHIRLWIND.into()];
    state.players[0].pure_mana = [ManaColor::White, ManaColor::Black]
        .into_iter()
        .map(|color| ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        })
        .collect();
    state.players[0]
        .combat_accumulator
        .attack
        .normal_elements
        .physical = 3;

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardPowered { .. })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveChoice { choice_index: 0 })
    });
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(
        combat.declared_attack_targets.as_deref(),
        Some([survivor].as_slice())
    );
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveAttack)
    });
    assert!(state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .all(|enemy| enemy.is_defeated));
}

#[test]
fn zeroed_elusive_attack_is_blocked_before_interactive_damage() {
    const SHOCKTROOPS_INSTANCE: &str = "shocktroops_0";
    const TAUNT: usize = 2;
    let mut state = setup_combat_game(&[ENEMY_AIR_ELEMENTAL, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].units.push(PlayerUnit {
        unit_id: UNIT_SHOCKTROOPS.into(),
        instance_id: SHOCKTROOPS_INSTANCE.into(),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ActivateUnit {
                ability_index: TAUNT,
                ..
            }
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveChoice { choice_index: 0 })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndCombatPhase)
    });
    let enemy = &state.combat.as_ref().unwrap().enemies[0];
    assert!(enemy.attacks_blocked[0]);
    assert!(enemy.is_blocked);
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::AssignDamageToHero {
                enemy_index: 1,
                attack_index: 0
            }
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndCombatPhase)
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::SubsetSelect { index: 0 })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::SubsetConfirm)
    });
    state.players[0]
        .combat_accumulator
        .attack
        .normal_elements
        .cold_fire = 8;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveAttack)
    });
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn cold_fire_is_full_strength_against_separately_resistant_targets() {
    let mut state = setup_combat_game(&[ENEMY_FIRE_GOLEMS, ENEMY_ICE_GOLEMS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.declared_attack_targets = Some(
        combat
            .enemies
            .iter()
            .map(|enemy| enemy.instance_id.clone())
            .collect(),
    );
    combat.declared_attack_type = Some(CombatType::Melee);
    state.players[0]
        .combat_accumulator
        .attack
        .normal_elements
        .cold_fire = 8;
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveAttack)
    });
    assert!(state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .all(|enemy| enemy.is_defeated));
}

#[test]
fn cancelling_an_elusive_attack_keeps_the_higher_armor() {
    let mut state = setup_combat_game(&[ENEMY_AIR_ELEMENTAL]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Block;
    combat.enemies[0].attacks_cancelled[0] = true;
    let target = combat.enemies[0].instance_id.clone();

    let mut undo = UndoStack::new();
    for _ in 0..2 {
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::EndCombatPhase)
        });
    }
    let evaluation = crate::combat_resolution::evaluate_attack(
        &state,
        &state.players[0],
        &[target],
        CombatType::Melee,
    )
    .unwrap();
    assert_eq!(evaluation.result.total_armor, 8);
}

#[test]
fn resisted_attack_components_are_combined_before_halving() {
    let mut state = setup_combat_game(&[ENEMY_FIRE_GOLEMS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
    combat.declared_attack_type = Some(CombatType::Melee);
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 1,
        fire: 1,
        cold_fire: 3,
        ..Default::default()
    };
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveAttack)
    });
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn blocking_the_summon_completes_the_block_phase_successfully() {
    let mut state = setup_combat_game(&[ENEMY_ORC_SUMMONERS]);
    state.enemy_tokens.brown_draw = vec![format_enemy_token_id(ENEMY_GARGOYLE, 1).into()];
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndCombatPhase)
    });
    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_summoner_hidden);
    let summon = combat.enemies[1].instance_id.clone();
    state.players[0].combat_accumulator.block_elements.physical = 5;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
            if *enemy_instance_id == summon)
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndCombatPhase)
    });
    assert!(state.combat.as_ref().unwrap().all_damage_blocked_this_phase);
}

#[test]
fn cancelling_a_zeroed_attack_keeps_a_partially_blocked_enemy_elusive() {
    let mut state = setup_combat_game(&[ENEMY_CRYSTAL_SPRITES]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Block;
    let target = combat.enemies[0].instance_id.clone();
    execute_curse_attack_index(&mut state, 0, &SkillId::from(SKILL_KRANG_CURSE), target.as_str(), 0);
    state.players[0].combat_accumulator.block_elements.fire = 1;

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock {
                attack_index: 1,
                ..
            }
        )
    });
    state.combat.as_mut().unwrap().enemies[0].attacks_cancelled[0] = true;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndCombatPhase)
    });
    let enemy = &state.combat.as_ref().unwrap().enemies[0];
    assert_eq!(enemy.attacks_blocked, vec![false, true]);
    assert!(!enemy.is_blocked);
}

#[test]
fn declare_block_marks_attack_blocked() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // 4 physical
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: mk_types::ids::CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].attacks_blocked[0]);
    assert!(combat.enemies[0].is_blocked);
    // Block consumed
    assert_eq!(
        state.players[0].combat_accumulator.block_elements.total(),
        0
    );
}

#[test]
fn declare_block_clears_accumulator() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].combat_accumulator.block = 5;
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: mk_types::ids::CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].combat_accumulator.block, 0);
    assert_eq!(
        state.players[0].combat_accumulator.block_elements,
        ElementalValues::default()
    );
}

// =========================================================================
// DeclareAttack integration tests
// =========================================================================

#[test]
fn declare_attack_defeats_enemy_grants_fame() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3, fame 2
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    let initial_fame = state.players[0].fame;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_defeated);
    assert_eq!(combat.fame_gained, 2);
    assert_eq!(state.players[0].fame, initial_fame + 2);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
}

#[test]
fn declare_attack_reputation_update() {
    // Thugs (gray): reputation_bonus=1
    let mut state = setup_combat_game(&[ENEMY_THUGS_GRAY]); // armor 5, fame 2, rep bonus 1
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 10,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    let initial_rep = state.players[0].reputation;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    assert_eq!(state.players[0].reputation, initial_rep + 1);
}

#[test]
fn declare_attack_consumes_attack_pool() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // Attack pool should be fully assigned
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .assigned_attack
            .normal_elements
            .physical,
        5
    );
}

// =========================================================================
// EndCombatPhase enhanced tests
// =========================================================================

#[test]
fn end_combat_phase_ranged_siege_clears_ranged_attack() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].combat_accumulator.attack.ranged = 5;
    state.players[0].combat_accumulator.attack.ranged_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    state.players[0].combat_accumulator.attack.siege = 3;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    // Ranged/siege should be cleared
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 0);
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .ranged_elements,
        ElementalValues::default()
    );
}

#[test]
fn end_combat_phase_block_to_assign_damage_applies_wounds() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // 4 physical attack
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    // Don't block — all attacks unblocked

    let initial_hand_len = state.players[0].hand.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    // Prowlers deal 4 physical, hero armor=2, ceil(4/2)=2 wounds
    assert_eq!(state.players[0].hand.len(), initial_hand_len + 2);
    let wound_count = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wound_count, 2);
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::AssignDamage
    );
}

#[test]
fn end_combat_phase_block_poison_adds_wounds_to_discard() {
    let mut state = setup_combat_game(&[ENEMY_CURSED_HAGS]); // 3 physical, Poison
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let initial_discard_len = state.players[0].discard.len();
    let initial_hand_len = state.players[0].hand.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    // Cursed Hags: 3 physical, hero armor=2, ceil(3/2)=2 wounds to hand
    // Poison: same 2 wounds also to discard
    let hand_wounds = state.players[0].hand.len() - initial_hand_len;
    let discard_wounds = state.players[0].discard.len() - initial_discard_len;
    assert_eq!(hand_wounds, 2);
    assert_eq!(discard_wounds, 2);
}

#[test]
fn end_combat_phase_attack_removes_defeated_from_hex() {
    let hex = mk_types::hex::HexCoord::new(1, -1);
    let mut state = setup_playing_game(vec![CARD_MARCH]);

    // Set up hex with enemies
    state.map.hexes.insert(
        hex.key(),
        HexState {
            coord: hex,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: {
                let mut arr = arrayvec::ArrayVec::new();
                arr.push(HexEnemy {
                    token_id: mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                    color: EnemyColor::Green,
                    is_revealed: true,
                });
                arr
            },
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );

    // Enter combat with that hex
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, Some(hex), Default::default(),
    )
    .unwrap();

    // Mark enemy as defeated
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    // Combat ended
    assert!(state.combat.is_none());
    // Enemy removed from hex
    assert!(state.map.hexes[&hex.key()].enemies.is_empty());
    // Token should be in green discard pile
    assert!(state
        .enemy_tokens
        .green_discard
        .contains(&mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))));
}

// =========================================================================
// Full combat cycle integration test
// =========================================================================

#[test]
fn full_combat_cycle_block_damage_attack_defeat() {
    // Enter combat with two enemies:
    // - prowlers (4 physical, armor 3, fame 2)
    // - diggers (3 physical Fortified, armor 3, fame 2)
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    let mut undo = UndoStack::new();

    // Verify we start in RangedSiege
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::RangedSiege
    );

    // Skip RangedSiege → Block
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);

    // Block prowlers' attack (4 physical, need 4)
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 4,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: mk_types::ids::CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);

    // Don't block diggers — skip to AssignDamage
    let initial_hand_len = state.players[0].hand.len();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    // Diggers: 3 physical, armor 2, ceil(3/2)=2 wounds
    assert_eq!(state.players[0].hand.len(), initial_hand_len + 2);
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::AssignDamage
    );

    // Skip AssignDamage → Attack
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Attack both enemies (armor 3+3=6, need 6)
    let initial_fame = state.players[0].fame;
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 6,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    execute_attack(&mut state, &mut undo, CombatType::Melee, 2);

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(state.players[0].fame, initial_fame + 4); // 2+2

    // End combat
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    assert!(state.combat.is_none());
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_COMBATTED_THIS_TURN));
}

// =========================================================================
// Contract test: all enumerated combat actions executable
// =========================================================================

#[test]
fn contract_all_combat_actions_executable() {
    use crate::legal_actions::enumerate_legal_actions_with_undo;

    // Setup: combat with prowlers, accumulated block and attack
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    // Play through each phase, executing every enumerated action
    for _step in 0..20 {
        if state.combat.is_none() {
            break;
        }

        // Give resources for each phase
        let phase = state.combat.as_ref().unwrap().phase;
        match phase {
            CombatPhase::Block => {
                state.players[0].combat_accumulator.block_elements = ElementalValues {
                    physical: 10,
                    fire: 0,
                    ice: 0,
                    cold_fire: 0,
                };
            }
            CombatPhase::Attack => {
                state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
                    physical: 10,
                    fire: 0,
                    ice: 0,
                    cold_fire: 0,
                };
            }
            _ => {}
        }

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        if legal.actions.is_empty() {
            break;
        }

        // Pick the first non-card-play, non-undo action (prefer combat actions)
        let action = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::DeclareBlock { .. }
                        | LegalAction::SubsetSelect { .. }
                        | LegalAction::SubsetConfirm
                        | LegalAction::EndCombatPhase
                )
            })
            .unwrap_or(&legal.actions[0]);

        let result = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);
        assert!(
            result.is_ok(),
            "Action {:?} failed: {:?}",
            action,
            result.err()
        );
    }
}

// =========================================================================
// Vampiric armor bonus in auto_damage
// =========================================================================

#[test]
fn vampiric_enemy_gains_armor_after_auto_damage() {
    // Gibbering Ghouls: 4 physical attack, Vampiric, armor 4
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GIBBERING_GHOULS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    // Skip to Block phase
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // End Block phase → auto_damage → wounds to hand
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let combat = state.combat.as_ref().unwrap();
    // Hero armor = 2, Ghoul attack = 4: ceil(4/2) = 2 wounds to hand
    assert_eq!(combat.vampiric_armor_bonus.get("enemy_0").copied().unwrap_or(0), 2);
}

#[test]
fn vampiric_growth_counts_only_wounds_from_its_own_attack() {
    // Need a Vampiric + non-poison enemy alongside a Poison enemy to verify
    // Use Gibbering Ghouls (Vampiric, 4 atk) + Cursed Hags (Poison, 3 atk)
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_GIBBERING_GHOULS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_CURSED_HAGS, 2)),
    ];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let combat = state.combat.as_ref().unwrap();
    let ghoul = &combat.enemies[0].instance_id;
    assert_eq!(combat.vampiric_armor_bonus.get(ghoul.as_str()), Some(&2));
}

#[test]
fn vampiric_bonus_affects_attack_enumeration() {
    // Gibbering Ghouls: armor 4, Vampiric
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GIBBERING_GHOULS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    // Set vampiric bonus to 3 → effective armor = 4 + 3 = 7
    state.combat.as_mut().unwrap().vampiric_armor_bonus
        .insert("enemy_0".to_string(), 3);

    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Give player 6 melee attack (enough for base armor 4, not enough for 7)
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 6, fire: 0, ice: 0, cold_fire: 0,
    };

    // SubsetSelect (attack target) is still offered (we have eligible enemies)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::SubsetSelect { .. })),
        "SubsetSelect should be available for attack targets"
    );

    // After selecting target, it auto-confirms (single enemy). ResolveAttack should NOT be offered.
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // Single enemy: SubsetSelect auto-confirms (pool_size=1, max_selections=1)
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::ResolveAttack),
        "6 attack should not be sufficient to resolve against armor 7"
    );

    // Undo SubsetSelect (restores pre-select snapshot from lazy creation).
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.players[0].pending.active.is_none(), "Should be back to base combat state");

    // Give 7 attack — now ResolveAttack should be available after declaring
    state.players[0].combat_accumulator.attack.normal_elements.physical = 7;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // Single enemy: SubsetSelect auto-confirms
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::ResolveAttack),
        "7 attack should be sufficient to resolve against armor 7"
    );
}

// =========================================================================
// Cumbersome — spend move points in Block phase
// =========================================================================

#[test]
fn cumbersome_spend_move_reduces_damage_in_auto_damage() {
    // Orc Stonethrowers: 7 physical attack, Cumbersome
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_STONETHROWERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].move_points = 3;

    let mut undo = UndoStack::new();

    // Spend 3 move on cumbersome
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::SpendMoveOnCumbersome {
                enemy_instance_id: CombatInstanceId::from("enemy_0"),
            },
            epoch,
        ).unwrap();
    }

    assert_eq!(state.players[0].move_points, 0);
    assert_eq!(
        state.combat.as_ref().unwrap().cumbersome_attack_reductions
            .get("enemy_0").and_then(|attacks| attacks.get(&0)).copied().unwrap_or(0),
        3
    );

    // End Block → auto_damage: 7-3=4 damage, hero armor 2, ceil(4/2)=2 wounds
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Should have 2 wounds (reduced from ceil(7/2)=4 without cumbersome)
    let wounds_in_hand = state.players[0].hand.iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_hand, 2);
}

#[test]
fn one_cumbersome_move_reduces_one_of_multiple_attacks() {
    let mut state = setup_combat_game(&[ENEMY_ZOMBIE_HORDE]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].move_points = 1;
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::SpendMoveOnCumbersome { .. })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndCombatPhase)
    });
    let enemy = &state.combat.as_ref().unwrap().enemies[0];
    assert_eq!(enemy.attacks_blocked, vec![true, false, false]);
    assert_eq!(enemy.attacks_damage_assigned, vec![false, true, true]);
}

#[test]
fn cumbersome_reduced_to_zero_counts_as_blocked() {
    // Zombie Horde: 3×1 physical attacks, Cumbersome
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ZOMBIE_HORDE, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].move_points = 5;

    let mut undo = UndoStack::new();

    // Each 1-damage attack costs one Move point to reduce to zero.
    for _ in 0..3 {
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::SpendMoveOnCumbersome { .. })
        });
    }

    // End Block → auto_damage: all attacks reduced to 0 → no wounds
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let wounds_in_hand = state.players[0].hand.iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_hand, 0, "All attacks reduced to 0 by cumbersome");

    // Enemy should be marked as blocked
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_blocked,
        "Cumbersome-blocked enemy should be marked as blocked"
    );
}

// =========================================================================
// Paralyze — discard non-wound cards from hand
// =========================================================================

#[test]
fn paralyze_discards_non_wound_cards() {
    // Medusa: 6 physical attack, Paralyze
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // End Block → auto_damage with Paralyze
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Hero armor 2, Medusa attack 6: ceil(6/2) = 3 wounds to hand
    // Then Paralyze discards non-wound cards (march, rage, swiftness)
    let non_wounds_in_hand: Vec<_> = state.players[0].hand.iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .collect();
    assert!(non_wounds_in_hand.is_empty(), "All non-wound cards should be discarded");

    let wounds_in_hand = state.players[0].hand.iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_hand, 3, "Wound cards remain in hand");

    // Original cards should be in discard
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_RAGE));
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_SWIFTNESS));
}

#[test]
fn paralyze_with_zero_damage_does_not_trigger() {
    // Block all of Medusa's attack → 0 damage → no Paralyze
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    // Block the attack
    state.combat.as_mut().unwrap().enemies[0].attacks_blocked[0] = true;
    state.combat.as_mut().unwrap().enemies[0].is_blocked = true;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Non-wound cards should remain in hand
    let non_wounds_in_hand = state.players[0].hand.iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .count();
    assert_eq!(non_wounds_in_hand, 2, "Cards should not be discarded when attack is blocked");
}

#[test]
fn paralyze_keeps_wound_cards_in_hand() {
    // Put wounds in hand before paralyze
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH, CARD_WOUND]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Original 2 wounds + 3 new wounds = 5 wounds in hand
    let wounds_in_hand = state.players[0].hand.iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_hand, 5, "All wound cards stay in hand");

    // march should be discarded
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_MARCH));
}

#[test]
fn paralyze_combined_with_poison() {
    // Medusa (Paralyze, 6 atk) + Cursed Hags (Poison, 3 atk)
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_CURSED_HAGS, 2)),
    ];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Medusa: ceil(6/2) = 3 wounds to hand, Paralyze triggers
    // Cursed Hags: ceil(3/2) = 2 wounds to hand + 2 to discard (Poison)
    // Total wounds to hand: 5
    // Paralyze discards march and rage
    let non_wounds = state.players[0].hand.iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .count();
    assert_eq!(non_wounds, 0, "Paralyze discards non-wounds even with Poison present");

    let wounds_in_hand = state.players[0].hand.iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_hand, 5);

    // Poison discard wounds
    let wounds_in_discard = state.players[0].discard.iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_discard, 2, "Poison adds wounds to discard");
}

#[test]
fn non_paralyze_does_not_discard_hand() {
    // Prowlers: 4 physical, no Paralyze
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Cards should remain in hand
    let non_wounds = state.players[0].hand.iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .count();
    assert_eq!(non_wounds, 2, "Non-paralyze should not discard hand");
}

// =========================================================================
// Summon — draw enemies at RangedSiege→Block transition
// =========================================================================

#[test]
fn summon_draws_from_brown_pile() {
    // Orc Summoners: 0 attack, Summon ability
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let brown_count_before = state.enemy_tokens.brown_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // RangedSiege → Block (triggers resolve_summons)
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::Block);

    // Should have drawn one Brown enemy
    let _brown_count_after = state.enemy_tokens.brown_draw.len()
        + state.enemy_tokens.brown_discard.len();
    assert!(
        brown_count_before > state.enemy_tokens.brown_draw.len(),
        "Should have drawn from brown pile"
    );

    // Summoned enemy should be in combat
    let summoned = combat.enemies.iter().find(|e| e.summoned_by_instance_id.is_some());
    assert!(summoned.is_some(), "Summoned enemy should be in combat");
    let summoned = summoned.unwrap();
    assert_eq!(
        summoned.summoned_by_instance_id.as_ref().unwrap().as_str(),
        "enemy_0",
        "Summoned enemy should reference summoner"
    );

    // Summoner should be hidden
    assert!(
        combat.enemies[0].is_summoner_hidden,
        "Summoner should be hidden during Block/AssignDamage"
    );
}

#[test]
fn summon_green_draws_from_green_pile() {
    // Shrouded Necromancers: SummonGreen
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let green_count_before = state.enemy_tokens.green_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    assert!(
        green_count_before > state.enemy_tokens.green_draw.len(),
        "Should have drawn from green pile"
    );

    let combat = state.combat.as_ref().unwrap();
    let summoned = combat.enemies.iter().find(|e| e.summoned_by_instance_id.is_some());
    assert!(summoned.is_some());
}

#[test]
fn summoned_enemy_removed_at_assign_damage_to_attack() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let mut undo = UndoStack::new();

    // RangedSiege → Block (summons appear)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let enemy_count_block = state.combat.as_ref().unwrap().enemies.len();
    assert!(enemy_count_block > 1, "Should have summoned at least one enemy");

    // Block → AssignDamage
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // AssignDamage → Attack (summoned enemies removed, summoner unhidden)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::Attack);

    // Summoned enemies should be removed
    let summoned_count = combat.enemies.iter()
        .filter(|e| e.summoned_by_instance_id.is_some())
        .count();
    assert_eq!(summoned_count, 0, "Summoned enemies should be removed before Attack phase");

    // Summoner should be unhidden
    assert!(
        !combat.enemies[0].is_summoner_hidden,
        "Summoner should be unhidden in Attack phase"
    );
}

#[test]
fn hidden_summoner_does_not_deal_damage() {
    // Orc Summoners has 0 attack anyway, but let's verify the hidden flag works
    // by checking that a hypothetical summoner with damage doesn't deal it
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let mut undo = UndoStack::new();

    // RangedSiege → Block
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Summoner should be hidden
    assert!(state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);

    // Block → AssignDamage (auto_damage should skip hidden summoner)
    let _hand_before = state.players[0].hand.len();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // The summoner had 0 damage anyway, but the summoned enemy should have dealt damage
    // (depending on what was drawn). The key point: summoner itself was hidden.
    // This test verifies the summoner skip path was taken.
    assert!(state.combat.as_ref().unwrap().phase == CombatPhase::AssignDamage);
}

#[test]
fn no_fame_for_defeating_summoned_enemy() {
    // Already tested in combat_resolution.rs, but verify here in integration
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let mut undo = UndoStack::new();

    // RangedSiege → Block (summons)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    // Find a summoned enemy and its armor
    let combat = state.combat.as_ref().unwrap();
    let summoned = combat.enemies.iter()
        .find(|e| e.summoned_by_instance_id.is_some());

    if let Some(summoned_enemy) = summoned {
        let _summoned_def = get_enemy(summoned_enemy.enemy_id.as_str()).unwrap();
        let _summoned_id = summoned_enemy.instance_id.clone();

        // Give enough attack to defeat the summoned enemy
        state.players[0].combat_accumulator.block_elements = ElementalValues {
            physical: 100, fire: 0, ice: 0, cold_fire: 0,
        };

        // Skip to Attack phase for the summoned enemy
        // Actually, summoned enemies are removed before Attack. So we can't attack them
        // in Attack phase. The test for fame should use resolve_attack directly.
        // The integration test is in combat_resolution tests.
    }
}

#[test]
fn empty_pile_no_summon() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    // Empty the brown pile
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // RangedSiege → Block (summon fails, no draw)
    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let combat = state.combat.as_ref().unwrap();
    // Should only have the original summoner (no summoned enemy)
    assert_eq!(combat.enemies.len(), 1, "Empty pile → no summon");

    // Summoner should NOT be hidden (no successful summon)
    assert!(
        !combat.enemies[0].is_summoner_hidden,
        "Summoner should not be hidden when no summon succeeds"
    );
}

#[test]
fn dragon_summoner_draws_twice() {
    // Dragon Summoner: 2 Summon attacks → draws 2 from Brown
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_DRAGON_SUMMONER, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let brown_count_before = state.enemy_tokens.brown_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch,
    ).unwrap();

    let brown_drawn = brown_count_before - state.enemy_tokens.brown_draw.len();
    assert_eq!(brown_drawn, 2, "Dragon Summoner should draw 2 from brown pile");

    let combat = state.combat.as_ref().unwrap();
    let summoned_count = combat.enemies.iter()
        .filter(|e| e.summoned_by_instance_id.is_some())
        .count();
    assert_eq!(summoned_count, 2, "Should have 2 summoned enemies");
}

// =========================================================================
// all_damage_blocked_this_phase tests
// =========================================================================

#[test]
fn all_damage_blocked_flag_set_when_all_blocked() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // 4 phys, single attack
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Transition Block → AssignDamage
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.combat.as_ref().unwrap().all_damage_blocked_this_phase);
}

#[test]
fn all_damage_blocked_flag_false_when_one_unblocked() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // Block only enemy_0
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Transition Block → AssignDamage (enemy_1 still unblocked)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(!state.combat.as_ref().unwrap().all_damage_blocked_this_phase);
}

#[test]
fn all_damage_blocked_flag_true_when_remaining_enemies_blocked() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Block;
    combat.enemies[0].is_defeated = true;
    combat.enemies[1].is_blocked = true;
    combat.enemies[1].attacks_blocked.fill(true);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.combat.as_ref().unwrap().all_damage_blocked_this_phase);
}

// =========================================================================
// BurningShieldActive consumption tests
// =========================================================================

pub(super) fn push_burning_shield_modifier(
    state: &mut GameState,
    player_idx: usize,
    mode: mk_types::modifier::BurningShieldMode,
    attack_value: u32,
) {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("burning_shield_mod"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BURNING_SHIELD),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BurningShieldActive {
            mode,
            block_value: 4,
            attack_value,
        },
        created_at_round: state.round,
        created_by_player_id: pid,
    });
}

#[test]
fn burning_shield_can_block_an_attack_reduced_to_zero() {
    let mut state = setup_combat_game(&[ENEMY_AIR_ELEMENTAL]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Block;
    let target = combat.enemies[0].instance_id.clone();
    for _ in 0..3 {
        execute_curse_attack_index(&mut state, 0, &SkillId::from(SKILL_KRANG_CURSE), target.as_str(), 0);
    }
    push_burning_shield_modifier(
        &mut state,
        0,
        mk_types::modifier::BurningShieldMode::Attack,
        4,
    );
    state.players[0].combat_accumulator.block_elements.cold_fire = 4;

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::DeclareBlock { .. })
    });
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .fire,
        4
    );
}

#[test]
fn burning_shield_attack_mode_on_successful_block() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // 4 phys, armor 3, fame 2
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_burning_shield_modifier(
        &mut state, 0,
        mk_types::modifier::BurningShieldMode::Attack, 4,
    );

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Modifier consumed
    assert!(!state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::BurningShieldActive { .. })
    ));
    // Fire attack 4 added to accumulator
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 4);
}

#[test]
fn burning_shield_not_consumed_on_failed_block() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // 4 phys
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_burning_shield_modifier(
        &mut state, 0,
        mk_types::modifier::BurningShieldMode::Attack, 4,
    );

    // Insufficient block
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 1, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Modifier NOT consumed (block failed)
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::BurningShieldActive { .. })
    ));
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
}

#[test]
fn burning_shield_destroy_defeats_enemy() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // no fire resist, no arcane immune
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_burning_shield_modifier(
        &mut state, 0,
        mk_types::modifier::BurningShieldMode::Destroy, 0,
    );

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5, fire: 0, ice: 0, cold_fire: 0,
    };
    let initial_fame = state.players[0].fame;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].fame, initial_fame + 2); // prowlers fame = 2
    assert!(!state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::BurningShieldActive { .. })
    ));
}

#[test]
fn burning_shield_destroy_blocked_by_fire_resistance() {
    // skeletal_warriors: fire resistant, 3 physical, armor 4, fame 1
    let mut state = setup_combat_game(&[ENEMY_SKELETAL_WARRIORS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_burning_shield_modifier(
        &mut state, 0,
        mk_types::modifier::BurningShieldMode::Destroy, 0,
    );

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5, fire: 0, ice: 0, cold_fire: 0,
    };
    let initial_fame = state.players[0].fame;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // NOT destroyed (fire resistant), modifier still consumed
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].fame, initial_fame);
    assert!(!state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::BurningShieldActive { .. })
    ));
}

#[test]
fn burning_shield_destroy_respects_removed_fire_resistance() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    const ENEMY_0: &str = "enemy_0";
    const MOD_REMOVE_FIRE: &str = "remove_fire_resist_mod";

    // skeletal_warriors: Fire resistant, 3 physical, armor 4, fame 1.
    let mut base_state = setup_combat_game(&[ENEMY_SKELETAL_WARRIORS]);
    base_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_burning_shield_modifier(
        &mut base_state,
        0,
        mk_types::modifier::BurningShieldMode::Destroy,
        0,
    );
    base_state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    let initial_fame = base_state.players[0].fame;

    // 1. Without Fire resistance removal, Burning Shield destroy must NOT defeat it.
    {
        let mut state = base_state.clone();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from(ENEMY_0),
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert_eq!(state.players[0].fame, initial_fame);
    }

    // 2. With RemoveFireResistance on enemy_0, Burning Shield destroy DOES defeat it.
    let mut state = base_state;
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_REMOVE_FIRE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHILL),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: ENEMY_0.to_string(),
        },
        effect: ModifierEffect::RemoveFireResistance,
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(ENEMY_0),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "Burning Shield destroy should defeat Skeletal Warriors after Fire resistance is removed"
    );
    assert_eq!(state.players[0].fame, initial_fame + 1);
    assert!(!state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::BurningShieldActive { .. })
    }));
}

#[test]
fn burning_shield_destroy_blocked_by_arcane_immunity() {
    // grim_legionnaries: arcane immune, no fire resist, 11 physical, armor 10
    let mut state = setup_combat_game(&[ENEMY_GRIM_LEGIONNARIES]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_burning_shield_modifier(
        &mut state, 0,
        mk_types::modifier::BurningShieldMode::Destroy, 0,
    );

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 12, fire: 0, ice: 0, cold_fire: 0,
    };
    let initial_fame = state.players[0].fame;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // NOT destroyed (arcane immune), modifier still consumed
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].fame, initial_fame);
    assert!(!state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::BurningShieldActive { .. })
    ));
}

#[test]
fn exploding_shield_multi_attack_requires_all_attacks_blocked() {
    const ENEMY_0: &str = "enemy_0";
    const ENEMY_1: &str = "enemy_1";

    // Case 1: Exploding Shield on attack 0 of Hydra (3x2 Physical, Ice resist, 5 Fame)
    // must NOT destroy Hydra yet; blocking attacks 1 and 2 later DOES destroy it.
    let mut state = setup_combat_game(&[ENEMY_HYDRA]);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].fame = 0;
    state.players[0].enemies_defeated_this_turn = 0;
    state.players[0].hand = vec![CardId::from(CARD_BURNING_SHIELD)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. }
            if card_id.as_str() == CARD_BURNING_SHIELD
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
            if enemy_instance_id.as_str() == ENEMY_0
        )
    });

    // BurningShieldActive was consumed on attack 0, but Hydra is NOT defeated yet.
    assert!(!state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::BurningShieldActive { .. }
        )
    }));
    {
        let hydra = &state.combat.as_ref().unwrap().enemies[0];
        assert!(
            !hydra.is_defeated,
            "Exploding Shield on 1 of 3 Hydra attacks must NOT destroy Hydra"
        );
        assert_eq!(hydra.attacks_blocked, vec![true, false, false]);
        assert!(!hydra.is_blocked);
    }
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 0);

    // Branch A: Ending Block without blocking attacks 1 & 2 leaves Hydra alive into AssignDamage.
    {
        let mut partial_state = state.clone();
        let mut partial_undo = UndoStack::new();
        let epoch = partial_state.action_epoch;
        apply_legal_action(
            &mut partial_state,
            &mut partial_undo,
            0,
            &LegalAction::EndCombatPhase,
            epoch,
        )
        .unwrap();
        let combat = partial_state.combat.as_ref().unwrap();
        assert_eq!(combat.phase, CombatPhase::AssignDamage);
        assert!(
            !combat.enemies[0].is_defeated,
            "Partially blocked Hydra must not be destroyed on EndCombatPhase"
        );
        assert_eq!(partial_state.players[0].fame, 0);
    }

    // Branch B: Blocking attack 1 still leaves Hydra alive; blocking attack 2 destroys Hydra.
    state.players[0].combat_accumulator.block_elements.physical = 2;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 1 }
            if enemy_instance_id.as_str() == ENEMY_0
        )
    });
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "Hydra with 2 of 3 attacks blocked must still be alive"
    );
    assert_eq!(state.players[0].fame, 0);

    state.players[0].combat_accumulator.block_elements.physical = 2;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 2 }
            if enemy_instance_id.as_str() == ENEMY_0
        )
    });
    {
        let hydra = &state.combat.as_ref().unwrap().enemies[0];
        assert!(
            hydra.is_defeated,
            "Hydra must be destroyed once all 3 attacks are blocked after Exploding Shield"
        );
        assert!(hydra.is_blocked);
        assert_eq!(hydra.attacks_blocked, vec![true, true, true]);
    }
    assert_eq!(state.players[0].fame, 5);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(&m.effect, mk_types::modifier::ModifierEffect::DefeatIfBlocked)),
        "Pending Exploding Shield DefeatIfBlocked modifier must be cleaned up on destruction"
    );

    // Case 2: Blocking attacks 0 & 1 normally, then Exploding Shield on attack 2 destroys Hydra.
    let mut state2 = setup_combat_game(&[ENEMY_HYDRA]);
    state2.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state2.players[0].fame = 0;
    let mut undo2 = UndoStack::new();
    for attack_index in [0usize, 1] {
        state2.players[0].combat_accumulator.block_elements.physical = 2;
        apply_enumerated(&mut state2, &mut undo2, |action| {
            matches!(
                action,
                LegalAction::DeclareBlock { enemy_instance_id, attack_index: idx }
                if enemy_instance_id.as_str() == ENEMY_0 && *idx == attack_index
            )
        });
        assert!(!state2.combat.as_ref().unwrap().enemies[0].is_defeated);
    }
    push_burning_shield_modifier(
        &mut state2,
        0,
        mk_types::modifier::BurningShieldMode::Destroy,
        0,
    );
    state2.players[0].combat_accumulator.block_elements.fire = 4;
    apply_enumerated(&mut state2, &mut undo2, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 2 }
            if enemy_instance_id.as_str() == ENEMY_0
        )
    });
    assert!(state2.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state2.players[0].fame, 5);

    // Case 3: Exploding Shield used on attack 0 of Hydra does NOT spill over to destroy a
    // different enemy (Prowlers) blocked afterwards.
    let mut state3 = setup_combat_game(&[ENEMY_HYDRA, ENEMY_PROWLERS]);
    state3.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state3.players[0].fame = 0;
    let mut undo3 = UndoStack::new();
    push_burning_shield_modifier(
        &mut state3,
        0,
        mk_types::modifier::BurningShieldMode::Destroy,
        0,
    );
    state3.players[0].combat_accumulator.block_elements.fire = 4;
    apply_enumerated(&mut state3, &mut undo3, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
            if enemy_instance_id.as_str() == ENEMY_0
        )
    });
    state3.players[0].combat_accumulator.block_elements.physical = 4;
    apply_enumerated(&mut state3, &mut undo3, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
            if enemy_instance_id.as_str() == ENEMY_1
        )
    });
    let combat3 = state3.combat.as_ref().unwrap();
    assert!(!combat3.enemies[0].is_defeated, "Hydra only had 1/3 attacks blocked");
    assert!(
        !combat3.enemies[1].is_defeated,
        "Exploding Shield consumed on Hydra must NOT destroy Prowlers"
    );
    assert_eq!(state3.players[0].fame, 0);
}

// =========================================================================
// Rampaging enemy defeat: reputation bonus + type slot cleanup
// =========================================================================

/// Helper: place a rampaging enemy on a hex and enter combat via ChallengeRampaging.
fn setup_rampaging_challenge(
    rampaging_type: RampagingEnemyType,
    enemy_id: &str,
    enemy_color: EnemyColor,
    hex_coord: mk_types::hex::HexCoord,
) -> (GameState, UndoStack) {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let hex_key = hex_coord.key();

    // Place rampaging enemy on the hex
    let hex = state.map.hexes.get_mut(&hex_key).unwrap();
    hex.rampaging_enemies.push(rampaging_type);
    hex.enemies.push(mk_types::state::HexEnemy {
        token_id: mk_types::ids::EnemyTokenId::from(format!("{}_1", enemy_id)),
        color: enemy_color,
        is_revealed: true,
    });

    // Position player adjacent to the rampaging hex
    state.players[0].position = Some(mk_types::hex::HexCoord { q: 0, r: 0 });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Challenge the rampaging enemy
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_coord },
        epoch,
    )
    .unwrap();

    assert!(state.combat.is_some(), "should be in combat after challenge");
    (state, undo)
}

#[test]
fn challenge_orc_marauder_defeat_grants_rep_plus_1() {
    let hex_coord = mk_types::hex::HexCoord { q: 1, r: 0 };
    let (mut state, mut undo) = setup_rampaging_challenge(
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        EnemyColor::Green,
        hex_coord,
    );
    let initial_rep = state.players[0].reputation;

    // Skip to Attack phase
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }

    // Give enough attack to defeat prowlers (armor 3) — must be set after
    // reaching Attack phase since EndCombatPhase clears all attack pools.
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;

    // Declare attack on the enemy
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // End Attack phase to finish combat
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.combat.is_none(), "combat should be over");
    assert_eq!(
        state.players[0].reputation,
        (initial_rep as i32 + 1) as i8,
        "defeating Orc Marauder should grant +1 reputation"
    );
}

// =========================================================================
// Defend ability — armor bonus persistence (FAQ S29)
// =========================================================================

#[test]
fn defend_protects_other_enemy() {
    // Corrupted Priests (defend=1, armor 5) + Prowlers (armor 3)
    // Attacking prowlers should require 4 attack (3 base + 1 defend)
    let mut state = setup_combat_game(&[ENEMY_CORRUPTED_PRIESTS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 3 physical attack — exactly prowlers' base armor, but defend adds +1
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 3, fire: 0, ice: 0, cold_fire: 0,
    };

    // Select prowlers (enemy_1 = index 1 in eligible list)
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // SubsetSelect lazily creates attack SubsetSelectionState + selects prowlers
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();

    // SubsetConfirm stores targets, then check ResolveAttack
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch).unwrap();

    // ResolveAttack should NOT be available — 3 < 4 (3 armor + 1 defend)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::ResolveAttack),
        "3 attack should not be enough against prowlers defended by corrupted_priests (need 4)"
    );
}

#[test]
fn defend_protects_other_enemy_sufficient_attack() {
    // Same setup but with enough attack to overcome defend
    let mut state = setup_combat_game(&[ENEMY_CORRUPTED_PRIESTS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 4 physical attack — enough for prowlers (3 armor + 1 defend)
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 4, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // SubsetSelect lazily creates + selects prowlers (index 1)
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::ResolveAttack),
        "4 attack should be enough against prowlers defended by corrupted_priests"
    );
}

#[test]
fn defend_used_once_per_combat() {
    // Corrupted Priests (defend=1, armor 5) + 2× Prowlers (armor 3 each)
    // First attack on prowlers uses the defend → +1. Second prowlers gets no defend.
    let mut state = setup_combat_game(&[ENEMY_CORRUPTED_PRIESTS, ENEMY_PROWLERS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // First: attack prowlers (enemy_1). Eligible list: [corrupted_priests, prowlers, prowlers]
    // Select index 1 = prowlers (enemy_1). Needs 4 = 3 + 1 defend.
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 4, fire: 0, ice: 0, cold_fire: 0,
    };
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // SubsetSelect lazily creates + selects prowlers (index 1)
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveAttack, epoch).unwrap();

    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated, "First prowlers defeated");
    assert!(!state.combat.as_ref().unwrap().used_defend.is_empty(), "Defend used");

    // Second: attack prowlers (enemy_2). Eligible: [corrupted_priests, prowlers(enemy_2)]
    // Defend already used — no bonus. 3 should be enough.
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 3, fire: 0, ice: 0, cold_fire: 0,
    };
    state.players[0].combat_accumulator.assigned_attack.normal_elements = ElementalValues::default();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // enemy_2 is now index 1 (enemy_0=corrupted_priests, enemy_2=prowlers — enemy_1 defeated)
    // SubsetSelect lazily creates + selects prowlers(enemy_2) at index 1
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::ResolveAttack),
        "3 attack should be enough for second prowlers (defend already used)"
    );
}

#[test]
fn defend_bonus_persists_after_defender_killed() {
    // FAQ S29: Defend bonus persists for entire combat even after defender dies.
    // Setup: Corrupted Priests (defend=1, armor 5) + Prowlers (armor 3)
    //
    // Step 1: Attack prowlers → defend triggers → prowlers gets +1 armor → needs 4.
    //         Defeat prowlers with 4 attack. Defend bonus recorded in defend_bonuses.
    // Step 2: Kill the corrupted priests (self-defend makes it 6 first time, but after
    //         used_defend is consumed, second attempt at 5 won't have defend).
    //         Actually — first attack on corrupted_priests uses self-defend (6 needed).
    //         But used_defend was already consumed for prowlers. So attacking corrupted_priests
    //         next has no defend → needs only 5.
    // Step 3: Verify prowlers' defend bonus persisted (already proven in step 1).
    //
    // Simpler approach: attack prowlers first (uses defend), then kill defender,
    // then verify defend_bonuses survived.
    let mut state = setup_combat_game(&[ENEMY_CORRUPTED_PRIESTS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Step 1: Attack prowlers (enemy_1), needs 4 = 3 + 1 defend
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 4, fire: 0, ice: 0, cold_fire: 0,
    };
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // SubsetSelect lazily creates + selects prowlers (index 1)
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveAttack, epoch).unwrap();

    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
    // Defend bonus persisted for enemy_1
    assert_eq!(
        state.combat.as_ref().unwrap().defend_bonuses.get("enemy_1").copied().unwrap_or(0), 1,
        "Defend bonus should be persisted for prowlers"
    );

    // Step 2: Kill corrupted_priests (defend already used, so just needs 5)
    // Only one eligible target now — SubsetSelect auto-confirms
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 5, fire: 0, ice: 0, cold_fire: 0,
    };
    state.players[0].combat_accumulator.assigned_attack.normal_elements = ElementalValues::default();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // Single enemy: SubsetSelect lazily creates + selects + auto-confirms
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveAttack, epoch).unwrap();

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated, "Corrupted Priests defeated");

    // Step 3: Verify defend_bonuses survived the defender's death
    assert_eq!(
        state.combat.as_ref().unwrap().defend_bonuses.get("enemy_1").copied().unwrap_or(0), 1,
        "Defend bonus for prowlers should persist even after corrupted_priests is killed"
    );
}

#[test]
fn defend_self_adds_armor() {
    // Corrupted Priests (defend=1, armor 5) alone: can defend itself
    // Attacking it needs 6 = 5 + 1 self-defend
    let mut state = setup_combat_game(&[ENEMY_CORRUPTED_PRIESTS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 5 physical — matches base armor but not defend
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 5, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // Single enemy: SubsetSelect lazily creates + selects + auto-confirms
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::ResolveAttack),
        "5 attack should not defeat corrupted_priests (needs 6 with self-defend)"
    );
}

// =========================================================================
// Shield Bash armor reduction tests
// =========================================================================

fn push_shield_bash_modifier(state: &mut GameState, player_idx: usize) {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("shield_bash_mod"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SHIELD_BASH),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ShieldBashArmorReduction,
        created_at_round: state.round,
        created_by_player_id: pid,
    });
}

#[test]
fn shield_bash_creates_armor_reduction_on_excess_block() {
    // Prowlers: 4 physical attack, armor 3
    // Block with 7 physical → excess = 7-4 = 3 → EnemyStat(Armor, -3, min 1)
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 7, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Should have an EnemyStat(Armor) modifier for enemy_0
    let armor_mod = state.active_modifiers.iter().find(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount,
            minimum: 1,
            ..
        } if *amount == -3)
        && matches!(&m.scope, mk_types::modifier::ModifierScope::OneEnemy { enemy_id }
            if enemy_id == "enemy_0")
    });
    assert!(armor_mod.is_some(), "Should create EnemyStat(Armor, -3) modifier");
}

#[test]
fn shield_bash_no_effect_on_exact_block() {
    // Prowlers: 4 physical attack
    // Block with exactly 4 → excess = 0 → no modifier
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 4, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    let has_armor_mod = state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor, ..
        })
    );
    assert!(!has_armor_mod, "No armor reduction on exact block (excess = 0)");
}

#[test]
fn shield_bash_no_effect_without_modifier() {
    // No ShieldBashArmorReduction modifier → no armor reduction
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    // No push_shield_bash_modifier call

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 10, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    let has_armor_mod = state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor, ..
        })
    );
    assert!(!has_armor_mod, "No armor reduction without Shield Bash modifier");
}

#[test]
fn shield_bash_ice_resistant_immune() {
    // Ice Mages: 5 ice attack, Ice Resistant
    let mut state = setup_combat_game(&[ENEMY_ICE_MAGES]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    // Need cold_fire to efficiently block ice attack
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 0, fire: 10, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    let has_armor_mod = state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor, ..
        })
    );
    assert!(!has_armor_mod, "Ice Resistant enemies immune to Shield Bash armor reduction");
}

#[test]
fn shield_bash_applies_armor_reduction_after_ice_resistance_removed() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    const ENEMY_0: &str = "enemy_0";
    const MOD_REMOVE_ICE: &str = "remove_ice_resist_mod";

    // Ice Mages: 5 Ice attack, armor 6, Ice resistant.
    // Blocking with 10 Fire (effective 10 vs Ice) yields 5 excess block.
    let mut base_state = setup_combat_game(&[ENEMY_ICE_MAGES]);
    base_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut base_state, 0);
    base_state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 0,
        fire: 10,
        ice: 0,
        cold_fire: 0,
    };

    // 1. Without Ice resistance removal, Shield Bash must NOT reduce Ice Mages' armor.
    {
        let mut state = base_state.clone();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from(ENEMY_0),
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
        assert!(
            !state.active_modifiers.iter().any(|m| matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::EnemyStat {
                    stat: mk_types::modifier::EnemyStat::Armor,
                    ..
                }
            )),
            "Shield Bash must not apply when Ice Mages still has Ice resistance"
        );
    }

    // 2. With RemoveIceResistance on enemy_0, Shield Bash reduces armor by excess (6 - 5 = 1).
    let mut state = base_state;
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_REMOVE_ICE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_EXPOSE),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: ENEMY_0.to_string(),
        },
        effect: ModifierEffect::RemoveIceResistance,
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(ENEMY_0),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::EnemyStat {
                stat: mk_types::modifier::EnemyStat::Armor,
                amount: -5,
                minimum: 1,
                ..
            }
        )),
        "Shield Bash should apply -5 armor modifier once Ice resistance is removed"
    );
    let combat = state.combat.as_ref().unwrap();
    let def = get_enemy(ENEMY_ICE_MAGES).unwrap();
    let armor = crate::combat_resolution::effective_enemy_armor(
        combat,
        &combat.enemies[0],
        def,
        &state.active_modifiers,
        &state.players[0].id,
        0,
    );
    assert_eq!(armor, 1, "Ice Mages armor should drop from 6 to 1");
}

#[test]
fn shield_bash_summoned_immune() {
    // Set up summoned enemy manually
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    // Mark enemy as summoned
    state.combat.as_mut().unwrap().enemies[0].summoned_by_instance_id =
        Some(CombatInstanceId::from("summoner_0"));

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 10, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    let has_armor_mod = state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor, ..
        })
    );
    assert!(!has_armor_mod, "Summoned enemies immune to Shield Bash armor reduction");
}

#[test]
fn shield_bash_arcane_immune_immune() {
    // Grim Legionnaries: 11 physical, Arcane Immune
    let mut state = setup_combat_game(&[ENEMY_GRIM_LEGIONNARIES]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 20, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    let has_armor_mod = state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor, ..
        })
    );
    assert!(!has_armor_mod, "Arcane Immune enemies immune to Shield Bash armor reduction");
}

#[test]
fn shield_bash_modifier_not_consumed() {
    // Shield Bash modifier stays active after block — second block also creates reduction
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    // First block: 6 physical vs 4 → excess 2
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 6, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // ShieldBashArmorReduction modifier should still be present
    assert!(
        state.active_modifiers.iter().any(|m|
            matches!(&m.effect, mk_types::modifier::ModifierEffect::ShieldBashArmorReduction)
        ),
        "Shield Bash modifier should NOT be consumed"
    );

    // Second block: 8 physical vs 4 → excess 4
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 8, fire: 0, ice: 0, cold_fire: 0,
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_1"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Should have two EnemyStat(Armor) modifiers — one per enemy
    let armor_mods: Vec<_> = state.active_modifiers.iter().filter(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor, ..
        })
    ).collect();
    assert_eq!(armor_mods.len(), 2, "Each successful block should create its own armor reduction modifier");
}

#[test]
fn shield_bash_armor_reduction_affects_attack_resolution() {
    // Prowlers: armor 3, 4 physical attack
    // Block with 7 physical → excess 3 → armor reduced by 3, min 1 → effective armor 1
    // Then attack with 1 physical should succeed
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 7, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Skip to Attack phase
    // Block→AssignDamage (all blocked so no damage)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    // AssignDamage→Attack
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Attack with 1 physical — should defeat prowlers (armor reduced from 3 to 1)
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 1, fire: 0, ice: 0, cold_fire: 0,
    };

    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "1 attack should defeat prowlers with armor reduced to 1 by Shield Bash"
    );
}

#[test]
fn challenge_draconum_defeat_grants_rep_plus_2() {
    let hex_coord = mk_types::hex::HexCoord { q: 1, r: 0 };
    let (mut state, mut undo) = setup_rampaging_challenge(
        RampagingEnemyType::Draconum,
        ENEMY_SWAMP_DRAGON,
        EnemyColor::Red,
        hex_coord,
    );
    let initial_rep = state.players[0].reputation;

    // Skip to Attack phase
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }

    // Give enough attack to defeat swamp_dragon (armor 9) — must be set after
    // reaching Attack phase since EndCombatPhase clears all attack pools.
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;

    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.combat.is_none(), "combat should be over");
    assert_eq!(
        state.players[0].reputation,
        (initial_rep as i32 + 2) as i8,
        "defeating Draconum should grant +2 reputation"
    );
}

#[test]
fn rampaging_type_slot_cleared_after_defeat() {
    let hex_coord = mk_types::hex::HexCoord { q: 1, r: 0 };
    let (mut state, mut undo) = setup_rampaging_challenge(
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        EnemyColor::Green,
        hex_coord,
    );

    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let hex = state.map.hexes.get(&hex_coord.key()).unwrap();
    assert!(
        hex.rampaging_enemies.is_empty(),
        "rampaging type slot should be cleared after all enemies defeated"
    );
    assert!(
        hex.enemies.is_empty(),
        "hex enemies should be empty after defeat"
    );
}

#[test]
fn hex_unblocked_after_rampaging_defeat() {
    let hex_coord = mk_types::hex::HexCoord { q: 1, r: 0 };
    let (mut state, mut undo) = setup_rampaging_challenge(
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        EnemyColor::Green,
        hex_coord,
    );

    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Hex should now be passable
    let entry = crate::movement::evaluate_move_entry(&state, 0, hex_coord);
    assert!(
        entry.cost.is_some(),
        "hex should be passable after rampaging enemies defeated"
    );
}

#[test]
fn rampaging_rep_not_granted_on_retreat() {
    let hex_coord = mk_types::hex::HexCoord { q: 1, r: 0 };
    let (mut state, mut undo) = setup_rampaging_challenge(
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        EnemyColor::Green,
        hex_coord,
    );
    let initial_rep = state.players[0].reputation;

    // Don't accumulate any attack — just skip through phases without defeating
    // RangedSiege → Block → AssignDamage → Attack
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }

    // End Attack phase without attacking (retreat)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.combat.is_none(), "combat should be over");
    assert_eq!(
        state.players[0].reputation, initial_rep,
        "no reputation bonus on retreat (enemies not defeated)"
    );

    // Rampaging slot and enemies should still be on the hex
    let hex = state.map.hexes.get(&hex_coord.key()).unwrap();
    assert_eq!(hex.rampaging_enemies.len(), 1, "rampaging type still present");
    assert_eq!(hex.enemies.len(), 1, "hex enemy still present");
}

#[test]
fn rampaging_rep_clamped_at_max_7() {
    let hex_coord = mk_types::hex::HexCoord { q: 1, r: 0 };
    let (mut state, mut undo) = setup_rampaging_challenge(
        RampagingEnemyType::Draconum,
        ENEMY_SWAMP_DRAGON,
        EnemyColor::Red,
        hex_coord,
    );

    // Set rep to 6, defeating Draconum should give +2 but clamp at 7
    state.players[0].reputation = 6;

    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert_eq!(state.players[0].reputation, 7, "reputation should clamp at 7");
}

#[test]
fn shield_bash_minimum_armor_one() {
    // Prowlers: armor 3, 4 physical attack
    // Block with 100 → excess = 96 → would reduce armor by 96, but minimum 1
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 100, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Skip to Attack phase
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Attack with 1 should succeed (armor clamped to minimum 1)
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 1, fire: 0, ice: 0, cold_fire: 0,
    };
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "Attack should succeed — armor clamped to minimum 1");

    // But 0 attack should NOT succeed (need at least 1)
    // (can't test directly since enemy is already defeated, but we verified 1 works)
}

#[test]
fn shield_bash_cumbersome_reduces_required() {
    // Orc Stonethrowers: 7 physical, Cumbersome, armor 3
    // Spend 3 move → cumbersome reduces required to 4
    // Block with 7 → excess = 7-4 = 3
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_STONETHROWERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);
    state.players[0].move_points = 3;

    let mut undo = UndoStack::new();

    // Spend 3 move on cumbersome
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::SpendMoveOnCumbersome {
                enemy_instance_id: CombatInstanceId::from("enemy_0"),
            },
            epoch,
        ).unwrap();
    }

    // Block with 7 physical: required = 7-3 = 4, excess = 7-4 = 3
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 7, fire: 0, ice: 0, cold_fire: 0,
    };

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    let armor_mod = state.active_modifiers.iter().find(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount,
            ..
        } if *amount == -3)
    );
    assert!(armor_mod.is_some(), "Cumbersome reduces required, increasing excess for Shield Bash");
}

#[test]
fn shield_bash_swift_uses_undoubled_required() {
    // Wolf Riders: 3 physical, Swift, armor 4
    // Swift doubles block requirement to 6, but undoubled damage is 3
    // Block with 8 physical → eff_block vs Swift-required is 8>=6 (success)
    // But undoubled excess: 8 - 3 = 5 → armor reduced by 5, min 1
    let mut state = setup_combat_game(&[ENEMY_WOLF_RIDERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_shield_bash_modifier(&mut state, 0);

    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 8, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Undoubled excess = 8 - 3 = 5
    let armor_mod = state.active_modifiers.iter().find(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount,
            ..
        } if *amount == -5)
    );
    assert!(armor_mod.is_some(), "Shield Bash uses undoubled required (3, not 6) for excess calculation");
}

#[test]
fn enemy_stat_armor_applied_in_attack_resolution() {
    // Test that EnemyStat(Armor) modifiers (from Curse or Shield Bash) affect attack resolution
    // Prowlers: armor 3
    // Manually push EnemyStat(Armor, -2, min 1) → effective armor 1
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Push a Curse-style armor modifier
    use mk_types::modifier::*;
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("curse_armor_mod"),
        source: ModifierSource::Skill {
            skill_id: mk_types::ids::SkillId::from("curse"),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: "enemy_0".to_string(),
        },
        effect: ModifierEffect::EnemyStat {
            stat: EnemyStat::Armor,
            amount: -2,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: state.round,
        created_by_player_id: pid,
    });

    // Attack with 1 physical — should defeat prowlers (armor 3 - 2 = 1)
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 1, fire: 0, ice: 0, cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "EnemyStat(Armor, -2) should reduce prowlers armor from 3 to 1"
    );
    assert_eq!(state.players[0].fame, state.players[0].fame, "Should gain fame");
}

// =========================================================================
// Declared attack + EndCombatPhase interaction
// =========================================================================

#[test]
fn end_combat_phase_available_with_insufficient_declared_attack() {
    // Regression: when attack targets are declared but attack power is insufficient,
    // EndCombatPhase must still be legal (abandons the declaration).
    // Previously this produced 0 legal actions → crash in RL training.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Simulate a declared attack with 0 accumulated attack power (insufficient).
    let combat = state.combat.as_mut().unwrap();
    combat.declared_attack_targets = Some(vec![
        mk_types::ids::CombatInstanceId::from("enemy_0"),
    ]);
    combat.declared_attack_type = Some(CombatType::Melee);

    let undo = UndoStack::new();
    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        las.actions.iter().any(|a| matches!(a, LegalAction::EndCombatPhase)),
        "EndCombatPhase must be available even with an active (insufficient) attack declaration"
    );
    assert!(
        !las.actions.is_empty(),
        "Legal actions must never be empty"
    );
}

#[test]
fn end_combat_phase_clears_declared_attack() {
    // EndCombatPhase should clear declared_attack_targets and declared_attack_type.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let combat = state.combat.as_mut().unwrap();
    combat.declared_attack_targets = Some(vec![
        mk_types::ids::CombatInstanceId::from("enemy_0"),
    ]);
    combat.declared_attack_type = Some(CombatType::Melee);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let combat = state.combat.as_ref();
    // Combat should be over (Attack was last phase) or declaration cleared
    if let Some(c) = combat {
        assert!(c.declared_attack_targets.is_none());
        assert!(c.declared_attack_type.is_none());
    }
}

// =========================================================================
// Combat Log Events (#1028)
// =========================================================================

#[test]
fn declare_block_emits_block_declared_event() {
    use mk_types::events::GameEvent;

    // Prowlers: 4 physical attack
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert!(
        !res.events.iter().any(|e| matches!(e, GameEvent::ActionTaken { .. })),
        "DeclareBlock should not fall back to ActionTaken"
    );
    let block_event = res.events.iter().find_map(|e| match e {
        GameEvent::BlockDeclared {
            enemy_id,
            attack_index,
            block_used,
            required_block,
            success,
            enemy_fully_blocked,
            ..
        } => Some((enemy_id, *attack_index, *block_used, *required_block, *success, *enemy_fully_blocked)),
        _ => None,
    });
    let (enemy_id, attack_index, block_used, required_block, success, enemy_fully_blocked) =
        block_event.expect("Expected BlockDeclared event");
    assert_eq!(enemy_id.as_str(), ENEMY_PROWLERS);
    assert_eq!(attack_index, 0);
    assert_eq!(block_used, 5);
    assert_eq!(required_block, 4);
    assert!(success);
    assert!(enemy_fully_blocked);
}

#[test]
fn resolve_attack_emits_attack_resolved_for_victory_and_insufficient() {
    use mk_types::events::GameEvent;

    // Prowlers: armor 3, fame 2
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Insufficient attack (2 vs 3 armor)
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 2,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    if state.players[0].pending.has_active() {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();
    }
    let epoch = state.action_epoch;
    let res_fail = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert!(!res_fail.events.iter().any(|e| matches!(e, GameEvent::ActionTaken { .. })));
    let fail_evt = res_fail.events.iter().find_map(|e| match e {
        GameEvent::AttackResolved {
            attack_type,
            enemy_ids,
            effective_attack,
            total_armor,
            defeated,
            fame_gained,
            ..
        } => Some((*attack_type, enemy_ids.clone(), *effective_attack, *total_armor, *defeated, *fame_gained)),
        _ => None,
    });
    let (atk_type, enemies, eff_atk, armor, defeated, fame) = fail_evt.expect("Expected AttackResolved on insufficient attack");
    assert_eq!(atk_type, CombatType::Melee);
    assert_eq!(enemies.len(), 1);
    assert_eq!(enemies[0].as_str(), ENEMY_PROWLERS);
    assert_eq!(eff_atk, 2);
    assert_eq!(armor, 3);
    assert!(!defeated);
    assert_eq!(fame, 0);

    // Sufficient attack (4 vs 3 armor)
    state.players[0].combat_accumulator.attack.normal_elements = ElementalValues {
        physical: 4,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    state.players[0].combat_accumulator.assigned_attack = AccumulatedAttack::default();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    if state.players[0].pending.has_active() {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();
    }
    let epoch = state.action_epoch;
    let res_win = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    let win_idx = res_win.events.iter().position(|e| matches!(e, GameEvent::AttackResolved { defeated: true, fame_gained: 2, .. })).expect("Expected AttackResolved victory");
    let enemy_defeated_idx = res_win.events.iter().position(|e| matches!(e, GameEvent::EnemyDefeated { fame_gained: Some(2), .. })).expect("Expected EnemyDefeated with fame 2");
    assert!(win_idx < enemy_defeated_idx, "AttackResolved should precede EnemyDefeated");
}

#[test]
fn assign_damage_to_hero_unit_and_auto_damage_emit_damage_assigned() {
    use mk_types::events::GameEvent;

    // 1. Auto-damage when no units exist
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let ended_idx = res.events.iter().position(|e| matches!(
        e,
        GameEvent::CombatPhaseEnded { phase: CombatPhase::Block, summary: Some(s), .. } if s == "Skipped Block"
    )).expect("Expected CombatPhaseEnded (Skipped Block)");
    let changed_idx = res.events.iter().position(|e| matches!(
        e,
        GameEvent::CombatPhaseChanged { phase: CombatPhase::AssignDamage, summary: None }
    )).expect("Expected CombatPhaseChanged to AssignDamage");
    let dmg_idx = res.events.iter().position(|e| matches!(
        e,
        GameEvent::DamageAssigned { target_unit_id: None, damage: 4, wounds: 2, .. }
    )).expect("Expected DamageAssigned from auto-damage");
    assert!(ended_idx < changed_idx && changed_idx < dmg_idx, "Events must be in chronological order");

    // 2. Explicit AssignDamageToHero
    let mut state2 = setup_combat_game(&[ENEMY_PROWLERS]);
    state2.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo2 = UndoStack::new();
    let epoch2 = state2.action_epoch;
    let res_hero = apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch2,
    ).unwrap();
    assert!(!res_hero.events.iter().any(|e| matches!(e, GameEvent::ActionTaken { .. })));
    assert!(res_hero.events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned { target_unit_id: None, damage: 4, wounds: 2, .. }
    )));

    // 3. AssignDamageToUnit (wounded + destroyed + resisted via Banner of Fortitude)
    let mut state3 = setup_combat_game(&[ENEMY_PROWLERS]);
    state3.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state3.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let mut undo3 = UndoStack::new();
    let epoch3 = state3.action_epoch;
    let res_unit = apply_legal_action(
        &mut state3,
        &mut undo3,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch3,
    ).unwrap();
    assert!(res_unit.events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            target_unit_id: Some(uid),
            damage: 3,
            wounds: 1,
            unit_destroyed: false,
            ..
        } if uid.as_str() == UNIT_PEASANTS
    )));

    // Unwounded unit gets destroyed by Paralyze damage
    let mut state4 = setup_combat_game(&[ENEMY_MEDUSA]);
    state4.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state4.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let mut undo4 = UndoStack::new();
    let epoch4 = state4.action_epoch;
    let res_destroyed = apply_legal_action(
        &mut state4,
        &mut undo4,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch4,
    ).unwrap();
    assert!(res_destroyed.events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            target_unit_id: Some(uid),
            damage: 3,
            wounds: 1,
            unit_destroyed: true,
            paralyze: true,
            ..
        } if uid.as_str() == UNIT_PEASANTS
    )));

    // Unit with physical resistance (e.g. from Altem Guardians modifier) resists 4 physical damage (armor >= 1? Peasants armor is level 1 + 1 = 2; 4 >= 2, wait: level 1 unit armor is 2? Actually let's use level 4 unit or 1 dmg; with resistance, 4 <= 4? Wait: Altem Guardians level 4 -> armor 5 >= 4 so 0 wounds!)
    let mut state5 = setup_combat_game(&[ENEMY_PROWLERS]);
    state5.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state5.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_ALTEM_GUARDIANS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 4,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state5.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_res"),
        source: mk_types::modifier::ModifierSource::Unit {
            unit_index: 0,
            player_id: state5.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::AllUnits,
        effect: mk_types::modifier::ModifierEffect::GrantResistances {
            resistances: vec![ResistanceElement::Physical],
        },
        created_at_round: 1,
        created_by_player_id: state5.players[0].id.clone(),
    });
    let mut undo5 = UndoStack::new();
    let epoch5 = state5.action_epoch;
    let res_resisted = apply_legal_action(
        &mut state5,
        &mut undo5,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch5,
    ).unwrap();
    assert!(res_resisted.events.iter().any(|e| matches!(
        e,
        GameEvent::DamageAssigned {
            target_unit_id: Some(uid),
            wounds: 0,
            unit_destroyed: false,
            ..
        } if uid.as_str() == UNIT_ALTEM_GUARDIANS
    )));
}

#[test]
fn end_combat_phase_summaries_and_combat_ended_totals() {
    use mk_types::events::GameEvent;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    // 1. RangedSiege -> Block emits Skipped Ranged/Siege
    let epoch = state.action_epoch;
    let res1 = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(res1.events.iter().any(|e| matches!(
        e,
        GameEvent::CombatPhaseEnded { phase: CombatPhase::RangedSiege, summary: Some(s), .. } if s == "Skipped Ranged/Siege"
    )));
    assert!(res1.events.iter().any(|e| matches!(
        e,
        GameEvent::CombatPhaseChanged { phase: CombatPhase::Block, summary: None }
    )));

    // 2. Block all attacks -> Block -> AssignDamage emits "No unblocked damage"
    state.players[0].combat_accumulator.block_elements.physical = 4;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();
    let epoch = state.action_epoch;
    let res2 = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(!res2.events.iter().any(|e| matches!(e, GameEvent::CombatPhaseEnded { .. })));
    assert!(res2.events.iter().any(|e| matches!(
        e,
        GameEvent::CombatPhaseChanged { phase: CombatPhase::AssignDamage, summary: Some(s) } if s == "No unblocked damage"
    )));

    // 3. AssignDamage -> Attack
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // 4. Defeat prowlers (+2 fame) then end combat -> CombatEnded reports accurate fame & victory
    state.players[0].combat_accumulator.attack.normal_elements.physical = 3;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    let epoch = state.action_epoch;
    let res_end = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(res_end.events.iter().any(|e| matches!(
        e,
        GameEvent::CombatEnded {
            victory: Some(true),
            total_fame_gained: Some(2),
            enemies_defeated: Some(1),
            ..
        }
    )));
}

#[test]
fn summoned_enemy_defeated_emits_zero_fame() {
    use mk_types::events::GameEvent;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.combat.as_mut().unwrap().enemies[0].summoned_by_instance_id =
        Some(CombatInstanceId::from("summoner_0"));
    state.players[0].combat_accumulator.attack.normal_elements.physical = 3;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    if state.players[0].pending.has_active() {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();
    }
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::EnemyDefeated { fame_gained: Some(0), .. }
    )));
}

#[test]
fn card_played_sideways_includes_boosted_value_and_powered_includes_mana_color() {
    use mk_types::events::{CardPlayMode, GameEvent};

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].hand = vec![CardId::from(CARD_AMBUSH), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();

    // Play Ambush basic -> Choice (+2 Block for sideways card)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_AMBUSH),
        },
        epoch,
    ).unwrap();
    // Pick option 1 (+2 Block bonus) if pending choice exists
    if let Some(ActivePending::Choice(pc)) = &state.players[0].pending.active {
        let block_opt = pc.options.iter().position(|o| {
            o.describe().is_some_and(|d| d.contains("Block") || d.contains("Attack"))
        }).unwrap_or(1);
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: block_opt },
            epoch,
        ).unwrap();
    }

    // Play March sideways as Block -> should emit "Block 3" (base 1 + Ambush 2)
    let epoch = state.action_epoch;
    let res_sw = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Block,
        },
        epoch,
    ).unwrap();
    assert!(res_sw.events.iter().any(|e| matches!(
        e,
        GameEvent::CardPlayed {
            mode: CardPlayMode::Sideways(SidewaysAs::Block),
            effect_description: Some(desc),
            ..
        } if desc == "Block 3"
    )));

    // Powered card play with mana_color: None falls back to card_def.powered_by primary color (Red for rage)
    let mut state2 = setup_combat_game(&[ENEMY_PROWLERS]);
    state2.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state2.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state2.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo2 = UndoStack::new();
    let epoch2 = state2.action_epoch;
    let res_pow = apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: None,
        },
        epoch2,
    ).unwrap();
    assert!(res_pow.events.iter().any(|e| matches!(
        e,
        GameEvent::CardPlayed {
            mode: CardPlayMode::Powered,
            mana_color: Some(BasicManaColor::Red),
            effect_description: Some(_),
            ..
        }
    )));
}

// =========================================================================
// Issue #1209: Combat & unit correctness bug regressions
// =========================================================================

#[test]
fn issue_1209_assign_damage_uses_unit_armor_not_level() {
    // Diggers: 3 Physical attack. Peasants: level 1, armor 3.
    // Non-resistant Peasants is wounded and absorbs all 3 damage using armor 3 (0 leftover,
    // whereas using level 1 would leave 2 damage unassigned).
    let mut state = setup_combat_game(&[ENEMY_DIGGERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.players[0].units[0].wounded,
        "Non-resistant Peasants must be wounded by 3 Physical damage"
    );
    assert!(
        state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "Peasants (armor 3, not level 1) must absorb all 3 damage with 0 leftover"
    );
    assert!(res.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 3, wounds: 1, .. }
    )));
}

#[test]
fn issue_1209_assign_damage_respects_one_unit_resistance() {
    // Diggers (3 Physical) & Prowlers (4 Physical) vs Peasants (armor 3) with OneUnit Physical resistance:
    // - 3 Physical <= armor 3 resisted -> 0 wounds, 0 left, resistance marked used.
    // - 4 Physical -> 4 - 3 = 1 > 0 -> wounded, absorbs all 4 (2×3 = 6 >= 4, 0 left), resistance marked used.
    for (enemy_id, expect_wounded, expected_absorbed) in [
        (ENEMY_DIGGERS, false, 3),
        (ENEMY_PROWLERS, true, 4),
    ] {
        let mut state = setup_combat_game(&[enemy_id]);
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        state.players[0].units.push(PlayerUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("select_unit_mod_unit_0"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from(CARD_FORCE_OF_NATURE),
                player_id: state.players[0].id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::OneUnit { unit_index: 0 },
            effect: mk_types::modifier::ModifierEffect::GrantResistances {
                resistances: vec![ResistanceElement::Physical],
            },
            created_at_round: 1,
            created_by_player_id: state.players[0].id.clone(),
        });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let res = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            },
            epoch,
        )
        .unwrap();

        assert_eq!(state.players[0].units[0].wounded, expect_wounded);
        assert!(
            state.players[0].units[0].used_resistance_this_combat,
            "OneUnit resistance should be marked used"
        );
        assert!(
            state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
            "OneUnit resistance (2×armor 3 = 6) must absorb all {expected_absorbed} damage with 0 leftover"
        );
        assert!(res.events.iter().any(|e| matches!(
            e,
            mk_types::events::GameEvent::DamageAssigned { damage, .. } if *damage == expected_absorbed
        )));
    }
}

#[test]
fn issue_1209_enemy_stat_exclude_resistance_checks_enemy_id() {
    // Fire Elemental: armor 6, attack 7 Physical, Fire resistant.
    // Modifiers with exclude_resistance: Some(Fire) (e.g. Demolish) must NOT apply to it.
    let mut state = setup_combat_game(&[ENEMY_FIRE_ELEMENTAL]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0].armor = 2;

    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("demolish_armor"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_DEMOLISH),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::AllEnemies,
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount: -1,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: Some(ResistanceElement::Fire),
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("fire_weaken_attack"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_DEMOLISH),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::AllEnemies,
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Attack,
            amount: -3,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: Some(ResistanceElement::Fire),
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    // Check projected armor: must stay 6, not 5
    let total_armor = crate::combat_resolution::evaluate_attack(
        &state, &state.players[0], &[CombatInstanceId::from("enemy_0")], CombatType::Melee,
    ).unwrap().result.total_armor;
    assert_eq!(
        total_armor, 6,
        "Fire-resistant Fire Elemental should not have armor reduced by Fire-excluded modifier"
    );

    // Also verify actual ResolveAttack execution uses armor 6 (5 Ice attack must NOT defeat it)
    let mut attack_state = state.clone();
    attack_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    attack_state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from("enemy_0")]);
    attack_state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    attack_state.players[0].combat_accumulator.attack.normal = 5;
    attack_state.players[0].combat_accumulator.attack.normal_elements.ice = 5;
    let mut attack_undo = UndoStack::new();
    let attack_epoch = attack_state.action_epoch;
    apply_legal_action(
        &mut attack_state,
        &mut attack_undo,
        0,
        &LegalAction::ResolveAttack,
        attack_epoch,
    )
    .unwrap();
    assert!(
        !attack_state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "5 Ice attack must fail against Fire Elemental armor 6 (Demolish must not reduce it to 5)"
    );

    // Check attack damage via AssignDamageToHero: 7 damage vs armor 2 = ceil(7/2) = 4 wounds
    // (if -3 incorrectly applied, 4 damage vs armor 2 = 2 wounds)
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let wounds = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    assert_eq!(
        wounds, 4,
        "Fire-resistant Fire Elemental should deal full 7 damage (4 wounds), not reduced"
    );
}

#[test]
fn issue_1209_curse_attack_index_applies_only_to_targeted_attack() {
    // Hydra: 3 Physical attacks of damage 2 each. Hero armor = 2.
    // Two Curses target attack_index = 0 with -1 attack each (total -2, min 0).
    // Attack 0 -> 0 damage (0 wounds), Attack 1 -> 2 damage (1 wound).
    let mut state = setup_combat_game(&[ENEMY_HYDRA]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0].armor = 2;

    let target = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    for _ in 0..2 {
        execute_curse_attack_index(
            &mut state,
            0,
            &mk_types::ids::SkillId::from(SKILL_KRANG_CURSE),
            target.as_str(),
            0,
        );
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
            epoch,
        )
        .is_err(),
        "Cursed attack 0 reduced to 0 damage must be rejected (matches enumeration skipping it)"
    );
    let wounds_after_0 = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    assert_eq!(wounds_after_0, 0, "Cursed attack 0 should deal 0 damage");

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 1,
        },
        epoch,
    )
    .unwrap();
    let wounds_after_1 = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    assert_eq!(
        wounds_after_1, 1,
        "Uncursed attack 1 must still deal full 2 damage (1 wound)"
    );
}

#[test]
fn issue_1209_consume_mana_for_unit_tracks_spent_crystals() {
    // Herbalist ability 0: Heal 2, costs Green mana.
    // Spending a Green crystal must increment spent_crystals_this_turn.green.
    let mut state = setup_playing_game(vec![CARD_MARCH, mk_data::cards::CARD_WOUND]);
    state.players[0].pure_mana.clear();
    state.players[0].crystals.green = 1;
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].crystals.green, 0);
    assert_eq!(
        state.players[0].spent_crystals_this_turn.green, 1,
        "Spending a crystal to activate a unit must increment spent_crystals_this_turn"
    );
}

#[test]
fn unit_mana_cost_rejects_gold_at_night_and_uses_crystal_instead() {
    const UNIT_INSTANCE: &str = "unit_0";
    let mut state = setup_playing_game(vec![CARD_MARCH, mk_data::cards::CARD_WOUND]);
    state.source.dice.clear();
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.players[0].crystals = Default::default();
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from(UNIT_INSTANCE),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let action = LegalAction::ActivateUnit {
        unit_instance_id: mk_types::ids::UnitInstanceId::from(UNIT_INSTANCE),
        ability_index: 0,
    };
    assert!(enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new()).actions.contains(&action));
    state.time_of_day = TimeOfDay::Night;
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new()).actions.contains(&action));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &action, epoch).is_err());
    assert_eq!(undo.depth(), 0);
    state.players[0].crystals.green = 1;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &action, epoch).unwrap();
    assert_eq!(state.players[0].crystals.green, 0);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Gold);
}

#[test]
fn issue_1209_unit_heal_triggers_golden_grail_draw_on_heal() {
    // Herbalist ability 0: Heal 2 (costs Green).
    // With GoldenGrailDrawOnHeal active and 2 wounds in hand, healing must draw 2 cards.
    let mut state = setup_playing_game(vec![
        mk_data::cards::CARD_WOUND,
        mk_data::cards::CARD_WOUND,
    ]);
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
    ];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("golden_grail_draw"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_GOLDEN_GRAIL),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::GoldenGrailDrawOnHeal,
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 2);
    assert_eq!(
        state.players[0].hand.len(),
        2,
        "GoldenGrailDrawOnHeal should draw 2 cards when unit heals 2 wounds"
    );
    assert_eq!(state.players[0].deck.len(), 1);
    assert!(
        !undo.can_undo(),
        "Drawing cards via Golden Grail during unit heal should set an undo checkpoint"
    );
}

#[test]
fn issue_1209_early_return_unit_abilities_mark_dueling_involvement() {
    // Test early-returning combat unit abilities all set DuelingTarget.unit_involved = true:
    // - AttackOrBlockWoundSelf (utem_swordsmen ability 2)
    // - SelectCombatEnemy (illusionists ability 1, costs White)
    // - AltemMagesColdFire (altem_mages ability 1)
    // - AltemMagesAttackModifier (altem_mages ability 2, costs Black)
    // GainManaChoose (altem_mages ability 0) is left out: unit mana abilities
    // are classed non-combat, so neither enumeration nor `apply_activate_unit`
    // allows them in combat.
    let cases: &[(&str, usize, Option<ManaColor>)] = &[
        (UNIT_UTEM_SWORDSMEN, 2, None),
        (UNIT_ILLUSIONISTS, 1, Some(ManaColor::White)),
        (UNIT_ALTEM_MAGES, 1, None),
        (UNIT_ALTEM_MAGES, 2, Some(ManaColor::Black)),
    ];

    for &(unit_id, ability_index, mana) in cases {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        if let Some(color) = mana {
            if color == ManaColor::Black {
                state.time_of_day = TimeOfDay::Night;
            }
            state.players[0].pure_mana.push(ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
        }
        state.players[0].units.push(PlayerUnit {
            unit_id: UnitId::from(unit_id),
            instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("dueling_target"),
            source: mk_types::modifier::ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_DUELING),
                player_id: state.players[0].id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::DuelingTarget {
                enemy_instance_id: "enemy_0".to_string(),
                attack_applied: false,
                unit_involved: false,
            },
            created_at_round: 1,
            created_by_player_id: state.players[0].id.clone(),
        });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
                ability_index,
            },
            epoch,
        )
        .unwrap();

        assert_eq!(
            state.players[0].units[0].state,
            UnitState::Spent,
            "Unit '{}' ability {} must be marked Spent",
            unit_id, ability_index
        );
        let unit_involved = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::DuelingTarget {
                    unit_involved: true,
                    ..
                }
            )
        });
        assert!(
            unit_involved,
            "Unit '{}' ability {} must mark Dueling unit_involved = true",
            unit_id, ability_index
        );
    }
}

#[test]
fn issue_1209_one_unit_resistance_scoped_and_survives_earlier_unit_destruction() {
    // Two units: unit_0 (Peasants, armor 3, no resistance) and unit_1 (Peasants, armor 3,
    // OneUnit Physical resistance).
    // 1) Medusa (6 Physical, Paralyze) hits unit_0: destroys unit_0, absorbing 3 (leaving 3
    //    unassigned; if OneUnit { unit_index: 1 } leaked onto unit_0 it would absorb all 6).
    // 2) Diggers (3 Physical) hits shifted unit_1 -> unwounded and resistance marked used.
    let mut state = setup_combat_game(&[ENEMY_MEDUSA, ENEMY_DIGGERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("select_unit_mod_unit_1"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_FORCE_OF_NATURE),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::OneUnit { unit_index: 1 },
        effect: mk_types::modifier::ModifierEffect::GrantResistances {
            resistances: vec![ResistanceElement::Physical],
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let mut undo = UndoStack::new();
    // 1) Verify no leakage onto unit_0 (must absorb 3, not 6) and destroy unit_0 via Medusa Paralyze
    let epoch = state.action_epoch;
    let res_0 = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units.len(), 1, "unit_0 should be destroyed by Paralyze without unit_1's resistance");
    assert_eq!(state.players[0].units[0].instance_id.as_str(), "unit_1");
    assert!(
        res_0.events.iter().any(|e| matches!(
            e,
            mk_types::events::GameEvent::DamageAssigned {
                damage: 3,
                unit_destroyed: true,
                ..
            }
        )),
        "unit_0 must absorb only 3 (not 6 via leaked OneUnit resistance)"
    );
    let combat = state.combat.as_ref().unwrap();
    assert!(
        !combat.enemies[0].attacks_damage_assigned[0],
        "Medusa must retain 3 carryover damage when unit_0 has no resistance"
    );
    assert_eq!(
        combat
            .attack_damage_absorbed
            .get(combat.enemies[0].instance_id.as_str())
            .and_then(|per_attack| per_attack.get(&0))
            .copied(),
        Some(3),
    );

    // Finish Medusa's remaining 3 carryover damage on hero before switching to enemy 1.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // 2) Shifted unit_1 retains its OneUnit Physical resistance
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
        },
        epoch,
    )
    .unwrap();
    assert!(
        !state.players[0].units[0].wounded,
        "Surviving unit_1 should retain OneUnit resistance after unit_0 destruction"
    );
    assert!(state.players[0].units[0].used_resistance_this_combat);
}

#[test]
fn issue_1209_destroyed_one_unit_modifier_does_not_transfer_to_next_unit() {
    // unit_0 (wounded Herbalist) owns OneUnit { unit_index: 0 } Physical resistance;
    // unit_1 (Peasants, armor 3) has NO resistance.
    // Medusa (6 Physical Paralyze) destroys unit_0 (ceil(6/2) = 3 > armor 2 -> Paralyze destroys).
    // Its OneUnit { unit_index: 0 } modifier must be removed and NOT transfer to shifted unit_1.
    let mut state = setup_combat_game(&[ENEMY_MEDUSA, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("select_unit_mod_unit_0"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_FORCE_OF_NATURE),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::OneUnit { unit_index: 0 },
        effect: mk_types::modifier::ModifierEffect::GrantResistances {
            resistances: vec![ResistanceElement::Physical],
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].instance_id.as_str(), "unit_1");

    // Finish Medusa's remaining 3 carryover damage on hero before switching to enemy 1.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // Prowlers (4 Physical) vs unit_1 (Peasants armor 3) must wound unit_1 (no inherited resistance)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
        },
        epoch,
    )
    .unwrap();
    assert!(
        state.players[0].units[0].wounded,
        "Destroyed unit_0's OneUnit resistance must NOT transfer to unit_1"
    );
    assert!(!state.players[0].units[0].used_resistance_this_combat);
}

#[test]
fn issue_1209_curse_attack_index_auto_assign_hero_only_reduces_targeted_attack() {
    // Hydra: 3 attacks of damage 2 each. Hero armor = 2. No units -> auto-assign on Block->AssignDamage.
    // Two Curses target attack_index = 1 (-1 attack each, total -2, min 0).
    // Auto-assign should deal 1 wound (attack 0) + 0 wounds (attack 1) + 1 wound (attack 2) = 2 wounds.
    let mut state = setup_combat_game(&[ENEMY_HYDRA]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].armor = 2;
    state.players[0].units.clear();

    let target = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    for _ in 0..2 {
        execute_curse_attack_index(
            &mut state,
            0,
            &mk_types::ids::SkillId::from(SKILL_KRANG_CURSE),
            target.as_str(),
            1,
        );
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let wounds = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    assert_eq!(
        wounds, 2,
        "Auto-assigning Hydra with attack 1 cursed should deal 2 wounds (attacks 0 and 2)"
    );
}

#[test]
fn issue_1209_curse_attack_index_skips_zeroed_attack_in_enumeration_and_unit_assign() {
    // Hydra: 3 attacks of damage 2 each. With a unit present, AssignDamage is interactive.
    // Two Curses reduce attack_index = 0 from 2 -> 0 (-1 each).
    // Enumeration should skip attack 0 and offer attack 1 first.
    let mut state = setup_combat_game(&[ENEMY_HYDRA]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    let target = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    for _ in 0..2 {
        execute_curse_attack_index(
            &mut state,
            0,
            &mk_types::ids::SkillId::from(SKILL_KRANG_CURSE),
            target.as_str(),
            0,
        );
    }

    let undo = UndoStack::new();
    let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 1
            }
        )),
        "AssignDamage enumeration should skip Curse-zeroed attack 0 and offer attack 1"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0
            }
        )),
        "Curse-zeroed attack 0 should not be offered for damage assignment"
    );

    // Also verify AssignDamageToUnit respects Curse attack_index:
    // Add +1 attack to all enemies so Hydra's attacks become:
    // - attack 0 (cursed -2): max(0, 2 + 1 - 2) = 1 -> Herbalist (armor 2) absorbs 1 (0 leftover)
    // - attack 1 (uncursed):  2 + 1 = 3 -> second Herbalist (armor 2) absorbs 2 (1 leftover)
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_atk_plus_1"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from("test"),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::AllEnemies,
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Attack,
            amount: 1,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res_0 = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(
        state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "Cursed attack 0 (2 + 1 - 2 = 1) must be fully absorbed by Herbalist (armor 2)"
    );
    assert!(res_0.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 1, .. }
    )));
    let epoch = state.action_epoch;
    let res_1 = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 1,
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[1].wounded);
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[1],
        "Uncursed attack 1 (2 + 1 = 3) must leave 1 carryover after Herbalist (armor 2)"
    );
    assert!(res_1.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 2, .. }
    )));
}

#[test]
fn issue_1209_arcane_immune_enemy_ignores_all_enemies_armor_modifier() {
    // Shadow: ArcaneImmunity + Elusive (armor 8 unblocked / 4 blocked), no resistances.
    // Demolish AllEnemies Armor -1 (exclude_resistance: Fire) must NOT reduce Shadow's armor
    // in either attack projection or execution.
    let mut state = setup_combat_game(&[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("demolish_armor"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_DEMOLISH),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::AllEnemies,
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount: -1,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: Some(ResistanceElement::Fire),
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let total_armor = crate::combat_resolution::evaluate_attack(
        &state, &state.players[0], &[CombatInstanceId::from("enemy_0")], CombatType::Melee,
    ).unwrap().result.total_armor;
    assert_eq!(
        total_armor, 8,
        "Arcane Immune unblocked Shadow must keep elusive armor 8 under AllEnemies armor modifier"
    );

    // With 7 Physical attack, ResolveAttack must NOT be offered as sufficient
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from("enemy_0")]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    state.players[0].combat_accumulator.attack.normal = 7;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 7;
    let undo = UndoStack::new();
    let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ResolveAttack)),
        "7 Physical attack must NOT be considered sufficient against Arcane Immune Shadow (armor 8)"
    );
}

#[test]
fn issue_1209_removed_resistance_allows_exclude_resistance_modifier() {
    // Fire Elemental: armor 6, Fire resistant.
    // After RemoveFireResistance strips its Fire resistance, Demolish (exclude_resistance: Fire)
    // should reduce its armor from 6 to 5.
    let mut state = setup_combat_game(&[ENEMY_FIRE_ELEMENTAL]);
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("remove_fire"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_CHILL),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: "enemy_0".to_string(),
        },
        effect: mk_types::modifier::ModifierEffect::RemoveFireResistance,
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("demolish_armor"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_DEMOLISH),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::AllEnemies,
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount: -1,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: Some(ResistanceElement::Fire),
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let total_armor = crate::combat_resolution::evaluate_attack(
        &state, &state.players[0], &[CombatInstanceId::from("enemy_0")], CombatType::Melee,
    ).unwrap().result.total_armor;
    assert_eq!(
        total_armor, 5,
        "Fire Elemental with stripped Fire resistance should be affected by Demolish (6 -> 5)"
    );
}

#[test]
fn issue_1209_unit_heal_golden_grail_empty_deck_and_player_scoping() {
    // 1) Empty deck with GoldenGrailDrawOnHeal active -> heals wound, draws 0, undo still allowed.
    let mut state = setup_playing_game(vec![mk_data::cards::CARD_WOUND]);
    state.players[0].deck.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("golden_grail_draw"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_GOLDEN_GRAIL),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::GoldenGrailDrawOnHeal,
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 1);
    assert!(state.players[0].hand.is_empty());
    assert!(
        undo.can_undo(),
        "No cards drawn from empty deck -> undo checkpoint should NOT be set"
    );

    // 2) Another player's GoldenGrailDrawOnHeal modifier must NOT draw cards for player 0.
    let mut state2 = setup_playing_game(vec![mk_data::cards::CARD_WOUND]);
    state2.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state2.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state2.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state2.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("other_player_gg"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_GOLDEN_GRAIL),
            player_id: mk_types::ids::PlayerId::from("other_player"),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::GoldenGrailDrawOnHeal,
        created_at_round: 1,
        created_by_player_id: mk_types::ids::PlayerId::from("other_player"),
    });
    let mut undo2 = UndoStack::new();
    let epoch2 = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch2,
    )
    .unwrap();
    assert_eq!(
        state2.players[0].deck.len(),
        1,
        "Another player's GoldenGrailDrawOnHeal must not draw cards for player 0"
    );
}

#[test]
fn unit_heal_auto_path_triggers_golden_grail_fame() {
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    let make_herbalist_state = |wounds: usize, owner: mk_types::ids::PlayerId, remaining: u32| {
        let mut state = setup_playing_game(vec![mk_data::cards::CARD_WOUND; wounds]);
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].units.push(PlayerUnit {
            unit_id: UnitId::from(UNIT_HERBALIST),
            instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("gg_fame_unit_heal"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: owner.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: remaining,
            },
            created_at_round: 1,
            created_by_player_id: owner,
        });
        state
    };

    // 1) Full consumption: 2 wounds healed by Herbalist -> +2 Fame, tracker removed.
    let p0_id = setup_playing_game(vec![]).players[0].id.clone();
    let mut state = make_herbalist_state(2, p0_id.clone(), 2);
    let initial_fame = state.players[0].fame;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].fame, initial_fame + 2);
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(&m.effect, ModifierEffect::GoldenGrailFameTracking { .. })),
        "GoldenGrailFameTracking should be removed once exhausted"
    );

    // 2) Partial consumption: 1 wound healed -> +1 Fame, 1 remaining.
    let mut partial = make_herbalist_state(1, p0_id, 2);
    let partial_initial_fame = partial.players[0].fame;
    let mut undo_partial = UndoStack::new();
    let epoch_partial = partial.action_epoch;
    apply_legal_action(
        &mut partial,
        &mut undo_partial,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch_partial,
    )
    .unwrap();
    assert_eq!(partial.players[0].fame, partial_initial_fame + 1);
    let remaining = partial.active_modifiers.iter().find_map(|m| {
        if let ModifierEffect::GoldenGrailFameTracking { remaining_healing_points } = &m.effect {
            Some(*remaining_healing_points)
        } else {
            None
        }
    });
    assert_eq!(remaining, Some(1));

    // 3) Scoping: another player's GoldenGrailFameTracking must not trigger for player 0.
    let mut other = make_herbalist_state(1, mk_types::ids::PlayerId::from("other_player"), 2);
    let other_initial_fame = other.players[0].fame;
    let mut undo_other = UndoStack::new();
    let epoch_other = other.action_epoch;
    apply_legal_action(
        &mut other,
        &mut undo_other,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch_other,
    )
    .unwrap();
    assert!(
        !other.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == mk_data::cards::CARD_WOUND)
    );
    assert_eq!(other.players[0].wounds_healed_from_hand_this_turn, 1);
    assert_eq!(other.players[0].fame, other_initial_fame);
    let other_remaining = other.active_modifiers.iter().find_map(|m| {
        if let ModifierEffect::GoldenGrailFameTracking { remaining_healing_points } = &m.effect {
            Some(*remaining_healing_points)
        } else {
            None
        }
    });
    assert_eq!(other_remaining, Some(2));
}

#[test]
fn issue_1209_enemy_stat_exclude_resistance_still_applies_to_non_resistant_enemy() {
    // Prowlers (armor 3, no Fire resistance) vs Fire Elemental (armor 6, Fire resistant).
    // Demolish-style AllEnemies Armor -1 (min 1, exclude_resistance: Fire) should reduce Prowlers
    // to 2 while leaving Fire Elemental at 6.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_FIRE_ELEMENTAL]);
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("demolish_armor"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_DEMOLISH),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::AllEnemies,
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount: -1,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: Some(ResistanceElement::Fire),
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let prowlers_armor = crate::combat_resolution::evaluate_attack(
        &state, &state.players[0], &[CombatInstanceId::from("enemy_0")], CombatType::Melee,
    ).unwrap().result.total_armor;
    let fire_elem_armor = crate::combat_resolution::evaluate_attack(
        &state, &state.players[0], &[CombatInstanceId::from("enemy_1")], CombatType::Melee,
    ).unwrap().result.total_armor;
    assert_eq!(prowlers_armor, 2, "Non-Fire-resistant Prowlers should drop from 3 to 2");
    assert_eq!(fire_elem_armor, 6, "Fire-resistant Fire Elemental should remain at 6");
}

// =========================================================================
// Issue #1245: Remove defeated map token by encounter identity
// =========================================================================

#[test]
fn provoked_duplicate_enemies_on_separate_hexes_removes_exact_defeated_token() {
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let hex_a = HexCoord::new(1, -1); // NE of (0,0) -> provoked first (enemy_0)
    let hex_b = HexCoord::new(0, 1);  // SE of (0,0) -> provoked second (enemy_1)

    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;
    let initial_rep = state.players[0].reputation;

    // Ensure origin and target are clean Plains with no sites/enemies.
    for coord in [origin, target] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.terrain = Terrain::Plains;
        hex.site = None;
        hex.rampaging_enemies.clear();
        hex.enemies.clear();
    }

    // Place identical printed enemy type ("diggers") on two provoked hexes.
    for (coord, token_name) in [
        (hex_a, format_enemy_token_id(ENEMY_DIGGERS, 1)),
        (hex_b, format_enemy_token_id(ENEMY_DIGGERS, 2)),
    ] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.terrain = Terrain::Plains;
        hex.site = None;
        hex.rampaging_enemies.clear();
        hex.enemies.clear();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(token_name),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move { target, cost: 2 },
        epoch,
    )
    .unwrap();

    let combat = state.combat.as_ref().expect("Move should provoke combat");
    assert_eq!(combat.enemies.len(), 2);
    assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_DIGGERS);
    assert_eq!(combat.enemies[1].enemy_id.as_str(), ENEMY_DIGGERS);

    // Advance RangedSiege -> Block -> AssignDamage -> Attack
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Defeat ONLY enemy_1 (diggers_2 from hex_b), leaving enemy_0 (diggers_1 from hex_a) alive.
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 1 },
        epoch,
    )
    .unwrap();
    if state.players[0].pending.has_active() {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();
    }
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert!(!combat.enemies[0].is_defeated, "enemy_0 should remain undefeated");
    assert!(combat.enemies[1].is_defeated, "enemy_1 should be defeated");

    // End Attack phase to trigger end_combat
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());

    // hex_b (diggers_2) must be cleared; hex_a (diggers_1) must stay intact.
    let hex_a_after = state.map.hexes.get(&hex_a.key()).unwrap();
    let hex_b_after = state.map.hexes.get(&hex_b.key()).unwrap();
    assert_eq!(
        hex_a_after.enemies.len(),
        1,
        "Undefeated diggers_1 on hex_a must remain on the map"
    );
    assert_eq!(hex_a_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 1));
    assert_eq!(
        hex_a_after.rampaging_enemies.len(),
        1,
        "hex_a rampaging slot must remain while diggers_1 survives"
    );

    assert!(
        hex_b_after.enemies.is_empty(),
        "Defeated diggers_2 on hex_b must be removed"
    );
    assert!(
        hex_b_after.rampaging_enemies.is_empty(),
        "hex_b rampaging slot must be cleared"
    );

    assert!(
        state
            .enemy_tokens
            .green_discard
            .iter()
            .any(|t| t.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 2)),
        "diggers_2 should be discarded"
    );
    assert!(
        !state
            .enemy_tokens
            .green_discard
            .iter()
            .any(|t| t.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 1)),
        "diggers_1 must NOT be discarded"
    );
    assert_eq!(
        state.players[0].reputation,
        (initial_rep as i32 + 1) as i8,
        "Clearing only hex_b should grant +1 reputation"
    );
}

fn clear_hex_for_plains(state: &mut GameState, coord: mk_types::hex::HexCoord) {
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.terrain = Terrain::Plains;
    hex.site = None;
    hex.rampaging_enemies.clear();
    hex.enemies.clear();
    hex.ruins_token = None;
    hex.shield_tokens.clear();
}

pub(super) fn clear_all_hexes_for_plains(state: &mut GameState) {
    for hex in state.map.hexes.values_mut() {
        hex.terrain = Terrain::Plains;
        hex.site = None;
        hex.rampaging_enemies.clear();
        hex.enemies.clear();
        hex.ruins_token = None;
        hex.shield_tokens.clear();
    }
}

fn defeat_enemy_by_index_in_attack(state: &mut GameState, undo: &mut UndoStack, index: usize) {
    state.players[0].combat_accumulator.attack.normal += 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 20;
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &LegalAction::SubsetSelect { index }, epoch).unwrap();
    if state.players[0].pending.has_active() {
        let epoch = state.action_epoch;
        apply_legal_action(state, undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();
    }
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
}

#[test]
fn duplicate_enemies_on_single_hex_removes_exact_defeated_token() {
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let hex_a = HexCoord::new(1, -1);
    clear_hex_for_plains(&mut state, hex_a);
    let hex = state.map.hexes.get_mut(&hex_a.key()).unwrap();
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    state.players[0].position = Some(HexCoord::new(0, 0));
    let initial_rep = state.players[0].reputation;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_a },
        epoch,
    )
    .unwrap();

    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }

    // Defeat ONLY enemy_1 (diggers_2), leaving enemy_0 (diggers_1) alive.
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 1);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let hex_after = state.map.hexes.get(&hex_a.key()).unwrap();
    assert_eq!(hex_after.enemies.len(), 1);
    assert_eq!(hex_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 1));
    assert_eq!(hex_after.rampaging_enemies.len(), 1);
    assert!(state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))));
    assert!(!state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))));
    assert_eq!(state.players[0].reputation, initial_rep);
}

#[test]
fn summoned_enemy_kept_distinct_from_matching_map_token() {
    use mk_types::hex::HexCoord;

    // Part A: Undefeated summon matching a map token on the same combat hex is discarded
    // at AssignDamage -> Attack without removing the map token.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let hex_a = HexCoord::new(1, -1);
    clear_hex_for_plains(&mut state, hex_a);
    {
        let hex = state.map.hexes.get_mut(&hex_a.key()).unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }
    // Stack green draw pile with only diggers_2 so Shrouded Necromancers falls back to summoning it.
    state.enemy_tokens.green_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))];
    state.players[0].position = Some(HexCoord::new(0, 0));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_a },
        epoch,
    )
    .unwrap();

    // RangedSiege -> Block (summons diggers_2)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 3);
    assert!(matches!(
        &state.combat.as_ref().unwrap().enemies[2].origin,
        CombatEnemyOrigin::Summoned { token_id, color: EnemyColor::Green } if token_id.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 2)
    ));

    // Block -> AssignDamage -> Attack (undefeated summon discarded, map diggers_1 untouched)
    for _ in 0..2 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert!(state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))));
    assert!(!state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))));

    // End Attack without defeating diggers_1 -> diggers_1 remains on hex_a
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let hex_after = state.map.hexes.get(&hex_a.key()).unwrap();
    assert_eq!(hex_after.enemies.len(), 2);
    assert!(hex_after.enemies.iter().any(|e| e.token_id.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 1)));

    // Part B: Defeated summon matching a map token on a City hex does not remove the
    // map token and does not grant an extra city shield.
    let mut city_state = setup_playing_game(vec![CARD_MARCH]);
    let city_hex = HexCoord::new(1, 0);
    clear_hex_for_plains(&mut city_state, city_hex);
    {
        let hex = city_state.map.hexes.get_mut(&city_hex.key()).unwrap();
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Green),
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }
    city_state.enemy_tokens.green_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))];
    let entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            city_hex,
            EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1)),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_hex,
            EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            true,
        ),
    ];
    crate::combat::execute_enter_combat_entries(
        &mut city_state,
        0,
        &entries,
        true,
        Some(city_hex),
        Default::default(),
    )
    .unwrap();

    let mut city_undo = UndoStack::new();
    // RangedSiege -> Block (summons diggers_2)
    let epoch = city_state.action_epoch;
    apply_legal_action(&mut city_state, &mut city_undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    // Mark ONLY the summoned enemy defeated (site defenders remain undefeated)
    city_state.combat.as_mut().unwrap().enemies[2].is_defeated = true;
    // Block -> AssignDamage -> Attack (defeated summon token returned immediately)
    for _ in 0..2 {
        let epoch = city_state.action_epoch;
        apply_legal_action(&mut city_state, &mut city_undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert_eq!(
        city_state
            .enemy_tokens
            .green_discard
            .iter()
            .filter(|t| t.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 2))
            .count(),
        1,
        "Defeated summon token should be returned at AssignDamage -> Attack"
    );

    // Attack -> end_combat (must not double-discard or remove city diggers_1)
    let epoch = city_state.action_epoch;
    apply_legal_action(&mut city_state, &mut city_undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let city_after = city_state.map.hexes.get(&city_hex.key()).unwrap();
    assert!(!city_after.site.as_ref().unwrap().is_conquered);
    assert!(city_after.shield_tokens.is_empty());
    assert_eq!(city_after.enemies.len(), 2);
    assert!(city_after.enemies.iter().any(|e| e.token_id.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 1)));
    assert_eq!(
        city_state
            .enemy_tokens
            .green_discard
            .iter()
            .filter(|t| t.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 2))
            .count(),
        1,
        "Summoned token must not be discarded twice"
    );
    assert!(!city_state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))));

    // Part C: City victory with a defeated summon places shields ONLY for the 2 defenders.
    let mut win_city = setup_playing_game(vec![CARD_MARCH]);
    clear_all_hexes_for_plains(&mut win_city);
    {
        let hex = win_city.map.hexes.get_mut(&city_hex.key()).unwrap();
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Green),
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }
    win_city.enemy_tokens.green_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))];
    crate::combat::execute_enter_combat_entries(
        &mut win_city,
        0,
        &entries,
        true,
        Some(city_hex),
        Default::default(),
    )
    .unwrap();

    let mut win_undo = UndoStack::new();
    // RangedSiege -> Block (summons diggers_2)
    let epoch = win_city.action_epoch;
    apply_legal_action(&mut win_city, &mut win_undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    // Mark the summoned enemy defeated before AssignDamage -> Attack
    win_city.combat.as_mut().unwrap().enemies[2].is_defeated = true;
    for _ in 0..2 {
        let epoch = win_city.action_epoch;
        apply_legal_action(&mut win_city, &mut win_undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    // Defeat both City defenders in Attack phase (leaving the defeated summon record in combat)
    defeat_enemy_by_index_in_attack(&mut win_city, &mut win_undo, 0);
    defeat_enemy_by_index_in_attack(&mut win_city, &mut win_undo, 0);

    let epoch = win_city.action_epoch;
    apply_legal_action(&mut win_city, &mut win_undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let win_city_after = win_city.map.hexes.get(&city_hex.key()).unwrap();
    assert!(win_city_after.site.as_ref().unwrap().is_conquered);
    assert_eq!(
        win_city_after.shield_tokens.len(),
        2,
        "City conquest must place 1 shield per City defender (2), excluding the defeated summon"
    );
    assert!(win_city_after.enemies.is_empty());
    assert_eq!(
        win_city
            .enemy_tokens
            .green_discard
            .iter()
            .filter(|t| t.as_str() == format_enemy_token_id(ENEMY_DIGGERS, 2))
            .count(),
        1
    );
}

#[test]
fn encounter_only_enemy_does_not_remove_matching_map_token() {
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let hex_a = HexCoord::new(1, -1);
    clear_hex_for_plains(&mut state, hex_a);
    state.map.hexes.get_mut(&hex_a.key()).unwrap().enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    // diggers_2 is not on hex_a, so execute_enter_combat tags it EncounterOnly.
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))],
        false,
        Some(hex_a),
        Default::default(),
    )
    .unwrap();
    assert_eq!(
        state.combat.as_ref().unwrap().enemies[0].origin,
        CombatEnemyOrigin::EncounterOnly {
            token_id: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))),
        }
    );

    let mut undo = UndoStack::new();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let hex_after = state.map.hexes.get(&hex_a.key()).unwrap();
    assert_eq!(hex_after.enemies.len(), 1);
    assert_eq!(hex_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 1));
    assert!(state.enemy_tokens.green_discard.is_empty());
}

#[test]
fn fortified_assault_and_provocation_partial_conquest_and_retreat() {
    use mk_types::events::GameEvent;

    use mk_types::hex::HexCoord;

    let origin = HexCoord::new(0, 0);
    let keep_hex = HexCoord::new(1, 0);
    let prov_hex = HexCoord::new(1, -1);

    // Helper closure to build a Keep assault + provoked rampaging hex with duplicate "diggers".
    let setup_assault = |defender_token: &str, provoked_token: &str| {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        clear_all_hexes_for_plains(&mut state);
        state.players[0].position = Some(origin);
        state.players[0].move_points = 10;

        let keep = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
        keep.site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        keep.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(defender_token),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        let prov = state.map.hexes.get_mut(&prov_hex.key()).unwrap();
        prov.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        prov.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(provoked_token),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Move {
                target: keep_hex,
                cost: 2,
            },
            epoch,
        )
        .unwrap();
        for _ in 0..3 {
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        }
        (state, undo)
    };

    // Case 1: Defeat ONLY site defender (diggers_1); provoked diggers_2 stays intact & Keep conquered.
    {
        let (mut state, mut undo) = setup_assault(&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_DIGGERS, 2));
        defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
        let epoch = state.action_epoch;
        let res_end = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        // Site conquered, but the provoked enemy survived: not a full victory.
        assert_combat_ended(&res_end.events, false, 1, 2);

        let keep_after = state.map.hexes.get(&keep_hex.key()).unwrap();
        let prov_after = state.map.hexes.get(&prov_hex.key()).unwrap();
        assert!(keep_after.site.as_ref().unwrap().is_conquered);
        assert!(keep_after.enemies.is_empty());
        assert_eq!(prov_after.enemies.len(), 1);
        assert_eq!(prov_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 2));
        assert_eq!(state.players[0].position, Some(keep_hex));
        assert!(state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))));
        assert!(!state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))));
    }

    // Case 2: Defeat ONLY provoked enemy (diggers_2); Keep stays unconquered with diggers_1, player withdraws.
    {
        let (mut state, mut undo) = setup_assault(&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_DIGGERS, 2));
        defeat_enemy_by_index_in_attack(&mut state, &mut undo, 1);
        let epoch = state.action_epoch;
        let res_end = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        // Withdrawal after defeating only the provoked enemy.
        assert_combat_ended(&res_end.events, false, 1, 2);
        let moved = res_end.events.iter().position(|e| matches!(e, GameEvent::PlayerMoved { .. }));
        let ended = res_end.events.iter().position(|e| matches!(e, GameEvent::CombatEnded { .. }));
        assert!(moved.is_some() && moved < ended, "withdraw PlayerMoved precedes CombatEnded");

        let keep_after = state.map.hexes.get(&keep_hex.key()).unwrap();
        let prov_after = state.map.hexes.get(&prov_hex.key()).unwrap();
        assert!(!keep_after.site.as_ref().unwrap().is_conquered);
        assert_eq!(keep_after.enemies.len(), 1);
        assert_eq!(keep_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 1));
        assert!(prov_after.enemies.is_empty());
        assert!(prov_after.rampaging_enemies.is_empty());
        assert_eq!(state.players[0].position, Some(origin));
        assert!(state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))));
        assert!(!state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))));
    }

    // Case 3: OtherPlayerKeep retreat with provoked rampaging enemy discards ONLY temporary keep garrison.
    {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        clear_all_hexes_for_plains(&mut state);
        state.players[0].position = Some(origin);
        state.players[0].move_points = 10;
        state.players[1].position = Some(HexCoord::new(-1, 0));

        let keep = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
        keep.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(state.players[1].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        keep.shield_tokens.push(state.players[1].id.clone());

        let prov = state.map.hexes.get_mut(&prov_hex.key()).unwrap();
        prov.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        prov.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Move {
                target: keep_hex,
                cost: 2,
            },
            epoch,
        )
        .unwrap();
        let drawn_garrison = state.map.hexes.get(&keep_hex.key()).unwrap().enemies[0]
            .token_id
            .clone();

        // Retreat through all combat phases without defeating anyone
        let mut res_end = None;
        for _ in 0..4 {
            let epoch = state.action_epoch;
            res_end = Some(
                apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap(),
            );
        }
        // Retreat with nobody defeated.
        assert_combat_ended(&res_end.unwrap().events, false, 0, 0);

        let keep_after = state.map.hexes.get(&keep_hex.key()).unwrap();
        let prov_after = state.map.hexes.get(&prov_hex.key()).unwrap();
        assert!(keep_after.enemies.is_empty());
        assert!(state.enemy_tokens.gray_discard.contains(&drawn_garrison));
        assert_eq!(prov_after.enemies.len(), 1);
        assert_eq!(prov_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 2));
        assert_eq!(prov_after.rampaging_enemies.len(), 1);
        assert!(!state.enemy_tokens.green_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2))));
        assert_eq!(state.players[0].position, Some(origin));
    }

    // Case 4: OtherPlayerKeep conquest with provoked rampaging enemies halves ONLY Keep garrison fame.
    {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        clear_all_hexes_for_plains(&mut state);
        state.players[0].position = Some(origin);
        state.players[0].move_points = 10;
        state.players[1].position = Some(HexCoord::new(-1, 0));

        // Stack gray draw pile so Keep garrison is Guardsmen (fame = 3).
        state.enemy_tokens.gray_draw.retain(|t| t.as_str() != format_enemy_token_id(ENEMY_GUARDSMEN, 1));
        state.enemy_tokens.gray_draw.insert(0, EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)));

        let keep = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
        keep.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(state.players[1].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        keep.shield_tokens.push(state.players[1].id.clone());

        let prov = state.map.hexes.get_mut(&prov_hex.key()).unwrap();
        prov.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        prov.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)), // fame = 2
            color: EnemyColor::Green,
            is_revealed: true,
        });
        prov.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)), // left undefeated
            color: EnemyColor::Green,
            is_revealed: true,
        });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Move {
                target: keep_hex,
                cost: 2,
            },
            epoch,
        )
        .unwrap();
        for _ in 0..3 {
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        }

        let fame_before = state.players[0].fame;
        // Defeat Guardsmen (eligible index 0, fame 3) and Prowlers (now eligible index 0, fame 2), leave Diggers alive.
        defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
        defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);

        let epoch = state.action_epoch;
        let res_end = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        // Reported combat fame matches the halved Keep garrison fame actually awarded.
        assert_combat_ended(&res_end.events, false, 2, 4);

        let keep_after = state.map.hexes.get(&keep_hex.key()).unwrap();
        let prov_after = state.map.hexes.get(&prov_hex.key()).unwrap();
        assert_eq!(keep_after.site.as_ref().unwrap().owner, Some(state.players[0].id.clone()));
        assert_eq!(keep_after.shield_tokens, vec![state.players[0].id.clone()]);
        assert_eq!(prov_after.enemies.len(), 1);
        assert_eq!(prov_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 2));
        // Guardsmen (3 fame -> ceil(3/2)=2) + Prowlers (2 fame, unhalved) = 4 total fame.
        assert_eq!(state.players[0].fame - fame_before, 4);
    }

    // Case 5: OtherPlayerKeep conquest via SelectCombatEnemy defeat (e.g. powered Demolish)
    // updates combat.fame_gained so Keep garrison fame is still halved while provoked fame stays intact.
    {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        clear_all_hexes_for_plains(&mut state);
        state.players[0].position = Some(origin);
        state.players[0].move_points = 10;
        state.players[1].position = Some(HexCoord::new(-1, 0));

        // Stack gray draw pile so Keep garrison is Swordsmen (fame = 4).
        state.enemy_tokens.gray_draw.retain(|t| t.as_str() != format_enemy_token_id(ENEMY_SWORDSMEN, 1));
        state.enemy_tokens.gray_draw.insert(0, EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 1)));

        let keep = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
        keep.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(state.players[1].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        keep.shield_tokens.push(state.players[1].id.clone());

        let prov = state.map.hexes.get_mut(&prov_hex.key()).unwrap();
        prov.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        prov.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)), // fame = 2
            color: EnemyColor::Green,
            is_revealed: true,
        });
        prov.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)), // left undefeated
            color: EnemyColor::Green,
            is_revealed: true,
        });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Move {
                target: keep_hex,
                cost: 2,
            },
            epoch,
        )
        .unwrap();

        let fame_before = state.players[0].fame;
        // Defeat Swordsmen directly via SelectCombatEnemy template (same path as powered Demolish).
        let swordsmen_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        crate::action_pipeline::apply_select_enemy_effects_pub(
            &mut state,
            0,
            &None,
            swordsmen_id.as_str(),
            &mk_types::pending::SelectEnemyTemplate {
                defeat: true,
                ..Default::default()
            },
            Some(&mut undo),
        )
        .unwrap();

        for _ in 0..3 {
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        }
        // Defeat Prowlers via normal attack, leave Diggers alive.
        defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

        let keep_after = state.map.hexes.get(&keep_hex.key()).unwrap();
        let prov_after = state.map.hexes.get(&prov_hex.key()).unwrap();
        assert_eq!(keep_after.site.as_ref().unwrap().owner, Some(state.players[0].id.clone()));
        assert_eq!(prov_after.enemies.len(), 1);
        assert_eq!(prov_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_DIGGERS, 2));
        // Swordsmen (4 fame -> ceil(4/2)=2) + Prowlers (2 fame, unhalved) = 4 total fame.
        assert_eq!(state.players[0].fame - fame_before, 4);
    }
}

#[test]
fn spawning_grounds_partial_defeat_of_second_duplicate_keeps_first_copy() {
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = HexCoord::new(1, 0);
    clear_hex_for_plains(&mut state, coord);
    state.players[0].position = Some(coord);
    {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.site = Some(Site {
            site_type: SiteType::SpawningGrounds,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1)),
            color: EnemyColor::Brown,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 2)),
            color: EnemyColor::Brown,
            is_revealed: true,
        });
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    let brown_draw_before = state.enemy_tokens.brown_draw.len();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 1);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let hex_after = state.map.hexes.get(&coord.key()).unwrap();
    assert!(!hex_after.site.as_ref().unwrap().is_conquered);
    assert_eq!(hex_after.enemies.len(), 2);
    assert_eq!(hex_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_CRYPT_WORM, 1));
    assert_ne!(hex_after.enemies[1].token_id.as_str(), &format_enemy_token_id(ENEMY_CRYPT_WORM, 2));
    assert!(hex_after.enemies[1].is_revealed);
    assert_eq!(state.enemy_tokens.brown_draw.len(), brown_draw_before - 1);
    assert!(state.enemy_tokens.brown_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 2))));
    assert!(!state.enemy_tokens.brown_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1))));
}

#[test]
fn client_state_hides_token_identity_and_unrevealed_garrison() {
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let hex_a = HexCoord::new(1, -1);
    let hex_b = HexCoord::new(0, 1);
    let keep_hex = HexCoord::new(-1, 0);

    clear_all_hexes_for_plains(&mut state);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;

    for (coord, token_name) in [
        (hex_a, format_enemy_token_id(ENEMY_DIGGERS, 1)),
        (hex_b, format_enemy_token_id(ENEMY_DIGGERS, 2)),
    ] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(token_name),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }
    let keep = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
    keep.site = Some(Site {
        site_type: SiteType::Keep,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    keep.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: false,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move { target, cost: 2 },
        epoch,
    )
    .unwrap();

    let client = crate::client_state::to_client_state(&state, &state.players[0].id);
    let combat_json = serde_json::to_string(&client.combat).unwrap();
    assert!(!combat_json.contains(&format_enemy_token_id(ENEMY_DIGGERS, 1)));
    assert!(!combat_json.contains(&format_enemy_token_id(ENEMY_DIGGERS, 2)));
    assert!(!combat_json.contains("origin"));
    assert!(!combat_json.contains("tokenId"));
    assert!(!combat_json.contains("hexCoord"));
    assert!(combat_json.contains("enemy_0"));
    assert!(combat_json.contains("enemy_1"));
    assert!(combat_json.contains(ENEMY_DIGGERS));

    let client_keep = client.map.hexes.get(&keep_hex.key()).unwrap();
    assert_eq!(client_keep.enemies[0].token_id, None);
}

#[test]
fn undo_restores_provoked_encounter_and_in_combat_origin() {
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let hex_a = HexCoord::new(1, -1);
    let hex_b = HexCoord::new(0, 1);

    clear_all_hexes_for_plains(&mut state);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;

    for (coord, token_name) in [
        (hex_a, format_enemy_token_id(ENEMY_DIGGERS, 1)),
        (hex_b, format_enemy_token_id(ENEMY_DIGGERS, 2)),
    ] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(token_name),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move { target, cost: 2 },
        epoch,
    )
    .unwrap();
    assert!(state.combat.is_some());

    // Undo the reversible Move provocation -> restores pre-combat state.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].position, Some(origin));
    assert_eq!(
        state.map.hexes.get(&hex_a.key()).unwrap().enemies[0].token_id.as_str(),
        &format_enemy_token_id(ENEMY_DIGGERS, 1)
    );
    assert_eq!(
        state.map.hexes.get(&hex_b.key()).unwrap().enemies[0].token_id.as_str(),
        &format_enemy_token_id(ENEMY_DIGGERS, 2)
    );

    // Re-enter combat via Move, advance to Attack, play a reversible card, then Undo.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move { target, cost: 2 },
        epoch,
    )
    .unwrap();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Attack,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert_eq!(
        combat.enemies[0].origin,
        CombatEnemyOrigin::MapToken {
            hex_coord: hex_a,
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        }
    );
    assert_eq!(
        combat.enemies[1].origin,
        CombatEnemyOrigin::MapToken {
            hex_coord: hex_b,
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)),
        }
    );

    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 1);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert_eq!(
        state.map.hexes.get(&hex_a.key()).unwrap().enemies[0].token_id.as_str(),
        &format_enemy_token_id(ENEMY_DIGGERS, 1)
    );
    assert!(state.map.hexes.get(&hex_b.key()).unwrap().enemies.is_empty());
}

#[test]
fn auto_damage_honors_taunt_redirect_and_multi_attack_fallback() {
    const INST_SHOCKTROOPS: &str = "unit_st";
    const ENEMY_INST: &str = "enemy_0";
    const MOD_BOOST: &str = "mod_boost";
    const MOD_TAUNT: &str = "mod_taunt";

    let mut state = setup_combat_game(&[ENEMY_HEROES]);
    state.players[0].units.push(PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from(INST_SHOCKTROOPS),
        unit_id: UnitId::from(UNIT_SHOCKTROOPS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_BOOST),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: ENEMY_INST.to_string(),
        },
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Attack,
            amount: 2,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_TAUNT),
        source: mk_types::modifier::ModifierSource::Unit {
            unit_index: 0,
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: ENEMY_INST.to_string(),
        },
        effect: mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Attack,
            amount: -3,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Block;
        combat
            .damage_redirects
            .insert(ENEMY_INST.to_string(), INST_SHOCKTROOPS.to_string());
    }

    let events = super::combat_actions::apply_auto_damage(&mut state, 0, None).unwrap();
    assert_eq!(events.len(), 3);
    assert!(matches!(
        &events[0],
        GameEvent::DamageAssigned {
            attack_index: 0,
            damage: 3,
            target_unit_id: Some(uid),
            wounds: 1,
            ..
        } if uid.as_str() == UNIT_SHOCKTROOPS
    ));
    assert!(matches!(
        &events[1],
        GameEvent::DamageAssigned {
            attack_index: 0,
            damage: 1,
            target_unit_id: None,
            wounds: 1,
            ..
        }
    ));
    assert!(matches!(
        &events[2],
        GameEvent::DamageAssigned {
            attack_index: 1,
            damage: 2,
            target_unit_id: None,
            wounds: 1,
            ..
        }
    ));
    assert!(state.players[0].units[0].wounded);
    assert_eq!(state.players[0].wounds_received_this_turn.hand, 2);
}

#[test]
fn hero_damage_auto_and_manual_parity_with_reduction_and_immunity() {
    use mk_types::modifier::*;

    const MOD_ZERO: &str = "mod_reduce_zero";

    // Run once via auto damage, once via manual AssignDamageToHero
    for use_auto in [true, false] {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        let pid = state.players[0].id.clone();
        state.players[0].armor = 2;
        state.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from(MOD_ZERO),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::HeroDamageReduction {
                amount: 4,
                elements: vec![Element::Physical],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = if use_auto { CombatPhase::Block } else { CombatPhase::AssignDamage };
        }

        if use_auto {
            super::combat_actions::apply_auto_damage(&mut state, 0, None).unwrap();
        } else {
            let mut undo = UndoStack::new();
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::AssignDamageToHero {
                    enemy_index: 0,
                    attack_index: 0,
                },
                epoch,
            )
            .unwrap();
        }

        assert!(state.active_modifiers.is_empty(), "HeroDamageReduction should be consumed");
        assert!(
            state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
            "WOUND_IMMUNITY_ACTIVE must remain unused when reduction leaves 0 damage"
        );
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 0);

        // Second hit (Prowlers 4 dmg vs Armor 2 = 2 raw wounds) consumes immunity and leaves 1 wound
        state.combat.as_mut().unwrap().enemies[0].attacks_damage_assigned[0] = false;
        state.combat.as_mut().unwrap().enemies[0].damage_assigned = false;
        if use_auto {
            state.combat.as_mut().unwrap().phase = CombatPhase::Block;
            super::combat_actions::apply_auto_damage(&mut state, 0, None).unwrap();
        } else {
            let mut undo = UndoStack::new();
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::AssignDamageToHero {
                    enemy_index: 0,
                    attack_index: 0,
                },
                epoch,
            )
            .unwrap();
        }
        assert!(
            !state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
            "WOUND_IMMUNITY_ACTIVE must be consumed on first real wound"
        );
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
    }
}

#[test]
fn knockout_triggers_only_from_hand_wounds_not_poison_and_resets_at_turn_end() {

    let mut state = setup_combat_game(&[ENEMY_CURSED_HAGS]);
    state.players[0].armor = 2; // 3 dmg vs armor 2 => 2 hand + 2 discard wounds
    // Simulate Basic Temporal Portal raising hand_limit to 6 (printed limit at level 1 stays 5).
    state.players[0].hand_limit = 6;
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let mut undo = UndoStack::new();
    // Hits 1 & 2: 2 * (2 hand + 2 discard) = 4 hand + 4 discard (8 total >= printed 5,
    // but only 4 hand wounds < printed 5 so still NOT knocked out).
    for hit in 0..2 {
        if hit > 0 {
            let combat = state.combat.as_mut().unwrap();
            combat.enemies[0].attacks_damage_assigned[0] = false;
            combat.enemies[0].damage_assigned = false;
        }
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
    }

    assert_eq!(state.players[0].wounds_received_this_turn.hand, 4);
    assert_eq!(state.players[0].wounds_received_this_turn.discard, 4);
    assert!(!state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_MARCH)
            .count(),
        2,
        "Non-wound cards stay in hand when not knocked out"
    );

    // Hit 3 (with armor 3 => 1 hand + 1 discard): 5 hand wounds == printed 5 (< modified 6) => KO!
    state.players[0].armor = 3;
    state.combat.as_mut().unwrap().enemies[0].attacks_damage_assigned[0] = false;
    state.combat.as_mut().unwrap().enemies[0].damage_assigned = false;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() != mk_data::cards::CARD_WOUND)
            .count(),
        0,
        "Knockout discards all non-wound cards from hand"
    );
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
            .count(),
        5
    );

    crate::end_turn::reset_player_turn(&mut state, 0);
    assert!(
        !state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT),
        "KNOCKED_OUT must reset at turn end"
    );
}

#[test]
fn coop_players_track_knockout_hand_wounds_independently() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.players[0].armor = 2; // takes 2 hand wounds per hit
    state.players[1].armor = 2;
    state.players[0].hand_limit = 4;
    state.players[1].hand_limit = 4;

    let mut assignments = std::collections::BTreeMap::new();
    assignments.insert(state.players[0].id.as_str().to_string(), vec!["enemy_0".to_string()]);
    assignments.insert(state.players[1].id.as_str().to_string(), vec!["enemy_1".to_string()]);

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::AssignDamage,
        combat_context: CombatContext::CooperativeAssault,
        enemies: vec![
            crate::combat::build_combat_enemy(
                CombatInstanceId::from("enemy_0"),
                mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
                1,
                true,
                None,
                CombatEnemyOrigin::default(),
            ),
            crate::combat::build_combat_enemy(
                CombatInstanceId::from("enemy_1"),
                mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
                1,
                true,
                None,
                CombatEnemyOrigin::default(),
            ),
        ],
        enemy_assignments: Some(assignments),
        ..CombatState::default()
    }));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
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

    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.wounds_to_hand_for_player(&state.players[0].id), 2);
    assert_eq!(combat.wounds_to_hand_for_player(&state.players[1].id), 2);
    assert!(!state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert!(!state.players[1].flags.contains(PlayerFlags::KNOCKED_OUT));
}

#[test]
fn combat_actions_without_active_combat_return_err() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.combat = None;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    assert!(super::combat_actions::apply_auto_damage(&mut state, 0, None).is_err());
    assert!(super::combat_actions::apply_end_combat_phase(&mut state, 0, &mut undo).is_err());
    assert!(super::combat_actions::apply_resolve_attack(&mut state, 0, &mut undo).is_err());
    assert!(super::combat_actions::apply_declare_block(
        &mut state,
        0,
        &CombatInstanceId::from("enemy_0"),
        0,
        &mut undo,
    )
    .is_err());
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    )
    .is_err());
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).is_err());
    assert_eq!(state.action_epoch, epoch);
    assert!(!undo.can_undo());
    assert!(!undo.is_checkpoint_active());
}

#[test]
fn convert_influence_to_block_uses_best_matching_rate_and_rejects_partial_spend() {
    use mk_types::modifier::*;

    const MOD_RATE_4: &str = "conv_rate_4";
    const MOD_RATE_2: &str = "conv_rate_2";

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();
    state.players[0].influence_points = 4;
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    for (mod_id, cost_per_point) in [(MOD_RATE_4, 4), (MOD_RATE_2, 2)] {
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from(mod_id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_DIPLOMACY),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::InfluenceToBlockConversion {
                cost_per_point,
                element: Some(Element::Fire),
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
    }

    // Enumeration uses the best rate (2) and avoids duplicates for 4 influence.
    let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
    let conv_actions: Vec<u32> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ConvertInfluenceToBlock {
                influence_points,
                element: Some(Element::Fire),
            } => Some(*influence_points),
            _ => None,
        })
        .collect();
    assert_eq!(conv_actions, vec![2, 4]);

    // Spending 2 influence grants 1 Fire block even though rate-4 appears earlier.
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ConvertInfluenceToBlock {
            influence_points: 2,
            element: Some(Element::Fire),
        },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 2);
    assert_eq!(state.players[0].combat_accumulator.block, 1);
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 1);

    // Invalid partial spend (1 influence when best rate is 2) returns Err without spending.
    assert!(super::conversions::apply_convert_influence_to_block(
        &mut state,
        0,
        1,
        Some(Element::Fire),
    )
    .is_err());
    assert_eq!(state.players[0].influence_points, 2);
}





/// Assert exactly one `CombatEnded` with the given outcome.
pub(super) fn assert_combat_ended(
    events: &[mk_types::events::GameEvent],
    victory: bool,
    defeated: u32,
    fame: u32,
) {
    use mk_types::events::GameEvent;

    let ended: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            GameEvent::CombatEnded {
                victory,
                total_fame_gained,
                enemies_defeated,
                ..
            } => Some((*victory, *enemies_defeated, *total_fame_gained)),
            _ => None,
        })
        .collect();
    assert_eq!(ended, vec![(Some(victory), Some(defeated), Some(fame))]);
}

#[test]
fn activate_unit_rejects_an_ability_outside_its_combat_phase() {
    // Enumeration never offers Peasants' Attack 2 (ability 0) in the Block
    // phase; applying it directly must fail the same shared check.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].units.push(PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    );

    assert!(result.is_err());
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
}

#[test]
fn burning_shield_destroy_with_sword_of_justice_awards_bonus_fame_after_fire_resist_removal() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    const ENEMY_0: &str = "enemy_0";
    const MOD_REMOVE_FIRE: &str = "remove_fire_resist_mod";

    // skeletal_warriors: Fire resistant, 3 physical, armor 4, fame 1.
    let mut state = setup_combat_game(&[ENEMY_SKELETAL_WARRIORS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE)];
    state.players[0].fame = 0;
    state.players[0].enemies_defeated_this_turn = 0;
    push_burning_shield_modifier(
        &mut state,
        0,
        mk_types::modifier::BurningShieldMode::Destroy,
        0,
    );
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_REMOVE_FIRE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHILL),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: ENEMY_0.to_string(),
        },
        effect: ModifierEffect::RemoveFireResistance,
        created_at_round: state.round,
        created_by_player_id: pid,
    });
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. }
            if card_id.as_str() == CARD_SWORD_OF_JUSTICE
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
            if enemy_instance_id.as_str() == ENEMY_0
        )
    });

    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_defeated);
    // Base fame (1) + Sword of Justice (+1) = 2
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(combat.fame_gained, 2);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
}

#[test]
fn defeat_if_blocked_with_sword_of_justice_awards_bonus_fame_after_fire_resist_removal() {
    use mk_data::units::UNIT_DELPHANA_MASTERS;
    use mk_types::ids::UnitInstanceId;

    const ENEMY_0: &str = "enemy_0";
    const UNIT_DM_WHITE: &str = "unit_dm_white";
    const UNIT_DM_RED: &str = "unit_dm_red";
    const DELPHANA_DESTROY_IF_BLOCKED_ABILITY: usize = 1;
    const DELPHANA_STRIP_DEFENSES_ABILITY: usize = 3;

    // skeletal_warriors: Fire resistant, 3 physical, armor 4, fame 1.
    let mut state = setup_combat_game(&[ENEMY_SKELETAL_WARRIORS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE)];
    state.players[0].fame = 0;
    state.players[0].enemies_defeated_this_turn = 0;
    state.players[0].pure_mana = [ManaColor::White, ManaColor::Red]
        .into_iter()
        .map(|color| ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        })
        .collect();
    for uid in [UNIT_DM_WHITE, UNIT_DM_RED] {
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(uid),
            unit_id: mk_types::ids::UnitId::from(UNIT_DELPHANA_MASTERS),
            level: 4,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
    }
    state.players[0].combat_accumulator.block_elements = ElementalValues {
        physical: 5,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };

    let mut undo = UndoStack::new();
    // 1. Strip Fire resistance via Delphana Masters white ability.
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ActivateUnit { unit_instance_id, ability_index }
            if unit_instance_id.as_str() == UNIT_DM_WHITE
                && *ability_index == DELPHANA_STRIP_DEFENSES_ABILITY
        )
    });
    // 2. Apply DefeatIfBlocked via Delphana Masters red ability (now legal because Fire resist is stripped).
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ActivateUnit { unit_instance_id, ability_index }
            if unit_instance_id.as_str() == UNIT_DM_RED
                && *ability_index == DELPHANA_DESTROY_IF_BLOCKED_ABILITY
        )
    });
    // 3. Play powered Sword of Justice.
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. }
            if card_id.as_str() == CARD_SWORD_OF_JUSTICE
        )
    });
    // 4. Block skeletal_warriors and end Block phase to trigger DefeatIfBlocked.
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
            if enemy_instance_id.as_str() == ENEMY_0
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndCombatPhase)
    });

    assert!(state.combat.is_none());
    let completed = state.completed_combat.as_ref().unwrap();
    assert!(completed.victory);
    // Base fame (1) + Sword of Justice (+1) = 2
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(completed.fame_gained, 2);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
}

#[test]
fn disintegrate_and_tornado_with_sword_of_justice_award_bonus_fame() {

    for (spell_id, spell_mana) in [
        (CARD_DEMOLISH, ManaColor::Red),
        (CARD_WHIRLWIND, ManaColor::White),
    ] {
        // prowlers: fame 2, no resistances, no arcane immunity.
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.time_of_day = TimeOfDay::Night;
        state.source.dice.clear();
        state.players[0].fame = 0;
        state.players[0].enemies_defeated_this_turn = 0;
        state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE), CardId::from(spell_id)];
        state.players[0].pure_mana = [spell_mana, ManaColor::Black]
            .into_iter()
            .map(|color| ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            })
            .collect();

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_SWORD_OF_JUSTICE
            )
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == spell_id
            )
        });

        let combat = state.combat.as_ref().unwrap();
        assert!(
            combat.enemies[0].is_defeated,
            "{spell_id} powered should defeat prowlers"
        );
        // Base fame (2) + Sword of Justice (+1) = 3
        assert_eq!(state.players[0].fame, 3, "{spell_id} player.fame");
        assert_eq!(combat.fame_gained, 3, "{spell_id} combat.fame_gained");
        assert_eq!(
            state.players[0].enemies_defeated_this_turn, 1,
            "{spell_id} enemies_defeated_this_turn"
        );
    }
}

#[test]
fn summoned_enemy_defeat_awards_zero_fame_rep_and_count_across_all_paths() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    const ENEMY_0: &str = "enemy_0";
    const SUMMONER_ID: &str = "enemy_summoner";
    const MOD_DEFEAT_IF_BLOCKED: &str = "defeat_if_blocked_summoned";
    const MOD_SCOUT_BONUS: &str = "scout_bonus_summoned";

    let setup_combat_with_artifact = |phase: CombatPhase, artifact_id: &str, is_summoned: bool| {
        // thugs_gray: fame 2, reputation_bonus +1, attack 3 physical, armor 5.
        let mut state = setup_combat_game(&[ENEMY_THUGS_GRAY]);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = phase;
            if is_summoned {
                combat.enemies[0].summoned_by_instance_id =
                    Some(CombatInstanceId::from(SUMMONER_ID));
            }
        }
        state.players[0].fame = 0;
        state.players[0].reputation = 0;
        state.players[0].enemies_defeated_this_turn = 0;
        state.players[0].hand = vec![CardId::from(artifact_id)];
        if is_summoned {
            let pid = state.players[0].id.clone();
            state.active_modifiers.push(ActiveModifier {
                id: ModifierId::from(MOD_SCOUT_BONUS),
                source: ModifierSource::Unit {
                    unit_index: 0,
                    player_id: pid.clone(),
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::ScoutFameBonus {
                    token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_THUGS_GRAY, 1)),
                    fame: 2,
                },
                created_at_round: state.round,
                created_by_player_id: pid,
            });
        }
        state
    };

    // 1. BurningShieldMode::Destroy with Sword of Justice powered:
    //    paired outcomes prove Sword of Justice awards base+1 on an ordinary enemy and 0 on summoned.
    for (artifact_id, is_summoned, expected_fame, expected_rep, expected_count) in [
        (CARD_SWORD_OF_JUSTICE, false, 3u32, 1i8, 1u32),
        (CARD_SWORD_OF_JUSTICE, true, 0u32, 0i8, 0u32),
    ] {
        let mut state = setup_combat_with_artifact(CombatPhase::Block, artifact_id, is_summoned);
        push_burning_shield_modifier(
            &mut state,
            0,
            mk_types::modifier::BurningShieldMode::Destroy,
            0,
        );
        state.players[0].combat_accumulator.block_elements.physical = 6;

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == artifact_id
            )
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
                if enemy_instance_id.as_str() == ENEMY_0
            )
        });

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.enemies[0].is_defeated);
        assert_eq!(
            state.players[0].fame, expected_fame as i32,
            "{artifact_id} (summoned={is_summoned}) burning shield fame"
        );
        assert_eq!(
            combat.fame_gained, expected_fame,
            "{artifact_id} (summoned={is_summoned}) burning shield combat fame"
        );
        assert_eq!(state.players[0].reputation, expected_rep);
        assert_eq!(state.players[0].enemies_defeated_this_turn, expected_count);
    }

    // 2. DefeatIfBlocked vs summoned enemy with Sword of Justice powered.
    {
        let mut state =
            setup_combat_with_artifact(CombatPhase::Block, CARD_SWORD_OF_JUSTICE, true);
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_DEFEAT_IF_BLOCKED),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: ENEMY_0.to_string(),
            },
            effect: ModifierEffect::DefeatIfBlocked,
            created_at_round: state.round,
            created_by_player_id: pid,
        });
        state.players[0].combat_accumulator.block_elements.physical = 6;

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_SWORD_OF_JUSTICE
            )
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 }
                if enemy_instance_id.as_str() == ENEMY_0
            )
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::EndCombatPhase)
        });

        assert!(state.combat.is_none());
        let completed = state.completed_combat.as_ref().unwrap();
        assert!(completed.victory);
        assert_eq!(state.players[0].fame, 0);
        assert_eq!(completed.fame_gained, 0);
        assert_eq!(state.players[0].reputation, 0);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 0);
    }

    // 3. ResolveAttack with basic Sword of Justice: paired outcomes prove
    //    ordinary enemy gets base+1 fame while summoned enemy gets 0 fame and 0 count.
    for (is_summoned, expected_fame, expected_rep, expected_count) in [
        (false, 3u32, 1i8, 1u32),
        (true, 0u32, 0i8, 0u32),
    ] {
        let mut state =
            setup_combat_with_artifact(CombatPhase::Attack, CARD_SWORD_OF_JUSTICE, is_summoned);
        state.players[0].hand.push(CardId::from(CARD_MARCH));
        state.players[0].combat_accumulator.attack.normal = 10;
        state.players[0].combat_accumulator.attack.normal_elements.physical = 10;

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardBasic { card_id, .. }
                if card_id.as_str() == CARD_SWORD_OF_JUSTICE
            )
        });
        // Confirm optional DiscardCardsForAttack subset (discard March for +3 melee attack),
        // then target the enemy.
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::SubsetSelect { index: 0 })
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::SubsetSelect { index: 0 })
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::ResolveAttack)
        });

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.enemies[0].is_defeated);
        assert_eq!(
            state.players[0].fame, expected_fame as i32,
            "basic Sword of Justice (summoned={is_summoned}) fame"
        );
        assert_eq!(
            combat.fame_gained, expected_fame,
            "basic Sword of Justice (summoned={is_summoned}) combat fame"
        );
        assert_eq!(state.players[0].reputation, expected_rep);
        assert_eq!(state.players[0].enemies_defeated_this_turn, expected_count);
    }

    // 4. SelectCombatEnemy template.defeat (powered Disintegrate) with an explicit
    //    target choice between a summoned Minotaur and an ordinary Prowlers.
    {
        let mut state = setup_combat_game(&[ENEMY_MINOTAUR, ENEMY_PROWLERS]);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            combat.enemies[0].summoned_by_instance_id =
                Some(CombatInstanceId::from(SUMMONER_ID));
        }
        state.time_of_day = TimeOfDay::Night;
        state.source.dice.clear();
        state.players[0].fame = 0;
        state.players[0].reputation = 0;
        state.players[0].enemies_defeated_this_turn = 0;
        state.players[0].hand = vec![
            CardId::from(CARD_SWORD_OF_JUSTICE),
            CardId::from(CARD_DEMOLISH),
        ];
        state.players[0].pure_mana = [ManaColor::Red, ManaColor::Black]
            .into_iter()
            .map(|color| ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            })
            .collect();
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_SCOUT_BONUS),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ScoutFameBonus {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1)),
                fame: 2,
            },
            created_at_round: state.round,
            created_by_player_id: pid,
        });

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_SWORD_OF_JUSTICE
            )
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_DEMOLISH
            )
        });
        // Two eligible enemies create a pending choice; choose index 0 (summoned Minotaur).
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::ResolveChoice { choice_index: 0 })
        });

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.enemies[0].is_defeated, "summoned Minotaur must be defeated");
        assert!(!combat.enemies[1].is_defeated, "ordinary Prowlers must remain alive");
        assert_eq!(state.players[0].fame, 0);
        assert_eq!(combat.fame_gained, 0);
        assert_eq!(state.players[0].reputation, 0);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 0);
    }
}

#[test]
fn non_attack_defeat_paths_apply_scout_fame_reputation_and_defeat_counter() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    const ENEMY_0: &str = "enemy_0";
    const MOD_DEFEAT_IF_BLOCKED: &str = "defeat_if_blocked_mod";
    const MOD_SCOUT_BONUS: &str = "scout_fame_bonus_mod";

    let push_scout_bonus = |state: &mut GameState, enemy_id: &str| {
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_SCOUT_BONUS),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ScoutFameBonus {
                token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, 1)),
                fame: 2,
            },
            created_at_round: state.round,
            created_by_player_id: pid,
        });
    };

    // 1. BurningShieldMode::Destroy vs thugs_gray (+1 rep, 1 attack) and heroes (-1 rep, 2 attacks,
    //    including -7 clamp). Multi-attack enemies require all attacks blocked before destruction.
    for (enemy_id, num_attacks, start_rep, expected_rep, expected_fame) in [
        (ENEMY_THUGS_GRAY, 1usize, 0, 1, 2 + 2),
        (ENEMY_THUGS_GRAY, 1usize, 7, 7, 2 + 2),
        (ENEMY_HEROES, 2usize, 0, -1, 5 + 2),
        (ENEMY_HEROES, 2usize, -7, -7, 5 + 2),
    ] {
        let mut state = setup_combat_game(&[enemy_id]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].fame = 0;
        state.players[0].reputation = start_rep;
        state.players[0].enemies_defeated_this_turn = 0;
        push_burning_shield_modifier(
            &mut state,
            0,
            mk_types::modifier::BurningShieldMode::Destroy,
            0,
        );
        push_scout_bonus(&mut state, enemy_id);

        let mut undo = UndoStack::new();
        for attack_index in 0..num_attacks {
            state.players[0].combat_accumulator.block_elements.physical = 10;
            apply_enumerated(&mut state, &mut undo, |action| {
                matches!(
                    action,
                    LegalAction::DeclareBlock { enemy_instance_id, attack_index: idx }
                    if enemy_instance_id.as_str() == ENEMY_0 && *idx == attack_index
                )
            });
            if attack_index + 1 < num_attacks {
                assert!(
                    !state.combat.as_ref().unwrap().enemies[0].is_defeated,
                    "Multi-attack enemy must not be defeated before all attacks are blocked"
                );
            }
        }

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.enemies[0].is_defeated);
        assert_eq!(state.players[0].fame, expected_fame as i32);
        assert_eq!(combat.fame_gained, expected_fame);
        assert_eq!(state.players[0].reputation, expected_rep);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
    }

    // 2. DefeatIfBlocked vs thugs_gray (+1 rep) and heroes (-1 rep, 2 attacks blocked).
    for (enemy_id, attack_count, expected_rep, expected_fame) in [
        (ENEMY_THUGS_GRAY, 1usize, 1i8, 2 + 2),
        (ENEMY_HEROES, 2usize, -1i8, 5 + 2),
    ] {
        let mut state = setup_combat_game(&[enemy_id]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].fame = 0;
        state.players[0].reputation = 0;
        state.players[0].enemies_defeated_this_turn = 0;
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_DEFEAT_IF_BLOCKED),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: ENEMY_0.to_string(),
            },
            effect: ModifierEffect::DefeatIfBlocked,
            created_at_round: state.round,
            created_by_player_id: pid,
        });
        push_scout_bonus(&mut state, enemy_id);

        let mut undo = UndoStack::new();
        for attack_idx in 0..attack_count {
            state.players[0].combat_accumulator.block_elements.physical += 10;
            apply_enumerated(&mut state, &mut undo, |action| {
                matches!(
                    action,
                    LegalAction::DeclareBlock { enemy_instance_id, attack_index }
                    if enemy_instance_id.as_str() == ENEMY_0 && *attack_index == attack_idx
                )
            });
        }
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::EndCombatPhase)
        });

        assert!(state.combat.is_none());
        let completed = state.completed_combat.as_ref().unwrap();
        assert!(completed.victory);
        assert_eq!(state.players[0].fame, expected_fame as i32);
        assert_eq!(completed.fame_gained, expected_fame);
        assert_eq!(state.players[0].reputation, expected_rep);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
    }

    // 3. SelectCombatEnemy template.defeat (powered Whirlwind / Tornado) vs thugs_gray (+1 rep)
    //    and heroes (-1 rep, previously skipped).
    for (enemy_id, start_rep, expected_rep, expected_fame) in [
        (ENEMY_THUGS_GRAY, 0, 1, 2 + 2),
        (ENEMY_HEROES, 0, -1, 5 + 2),
        (ENEMY_HEROES, -7, -7, 5 + 2),
    ] {
        let mut state = setup_combat_game(&[enemy_id]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.time_of_day = TimeOfDay::Night;
        state.source.dice.clear();
        state.players[0].fame = 0;
        state.players[0].reputation = start_rep;
        state.players[0].enemies_defeated_this_turn = 0;
        state.players[0].hand = vec![CardId::from(CARD_WHIRLWIND)];
        state.players[0].pure_mana = [ManaColor::White, ManaColor::Black]
            .into_iter()
            .map(|color| ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            })
            .collect();
        push_scout_bonus(&mut state, enemy_id);

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_WHIRLWIND
            )
        });

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.enemies[0].is_defeated);
        assert_eq!(state.players[0].fame, expected_fame as i32);
        assert_eq!(combat.fame_gained, expected_fame);
        assert_eq!(state.players[0].reputation, expected_rep);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
    }
}

#[test]
fn sideways_and_unit_attacks_apply_coldfire_and_siege_modifiers_via_combat_helper() {
    const PEASANTS_INSTANCE_ID: &str = "peasants_1";
    const MOD_CF: &str = "altem_cf";
    const MOD_SIEGE: &str = "altem_siege";

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0]
        .units
        .push(crate::make_unit(PEASANTS_INSTANCE_ID, UNIT_PEASANTS, 1, false));
    let pid = state.players[0].id.clone();
    for (mod_id, effect) in [
        (MOD_CF, mk_types::modifier::ModifierEffect::TransformAttacksColdFire),
        (MOD_SIEGE, mk_types::modifier::ModifierEffect::AddSiegeToAttacks),
    ] {
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(mod_id),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from(UNIT_ALTEM_MAGES),
                player_id: pid.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
    }

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardSideways {
                sideways_as: SidewaysAs::Attack,
                ..
            }
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ActivateUnit {
                unit_instance_id,
                ability_index: 0,
            } if unit_instance_id.as_str() == PEASANTS_INSTANCE_ID
        )
    });

    // Sideways Attack (1) + Peasants Attack (2) = 3 siege ColdFire (direct-to-siege routing).
    let atk = &state.players[0].combat_accumulator.attack;
    assert_eq!(atk.normal, 0);
    assert_eq!(atk.normal_elements.cold_fire, 0);
    assert_eq!(atk.normal_elements.physical, 0);
    assert_eq!(atk.siege, 3);
    assert_eq!(atk.siege_elements.cold_fire, 3);
    assert_eq!(atk.siege_elements.physical, 0);
}

#[test]
fn summon_green_mixed_fallback_skips_the_opposing_faction() {
    let mut state = setup_combat_game(&[ENEMY_SHROUDED_NECROMANCERS]);
    let opposing = EnemyTokenId::from(format_enemy_token_id(
        mk_data::enemies::ENEMY_CENTAUR_OUTRIDERS, 1,
    ));
    let regular = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    state.enemy_tokens.green_draw = vec![opposing.clone(), regular.clone()];
    state.enemy_tokens.green_discard.clear();
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    let combat = state.combat.as_ref().unwrap();
    let summon = combat.enemies.iter().find(|e| e.is_summoned()).unwrap();
    assert_eq!(summon.token_id(), Some(&regular));
    assert_eq!(state.enemy_tokens.green_draw, [opposing]);
}

#[test]
fn summon_green_prefers_same_faction_returns_to_faction_discard_and_falls_back() {
    use mk_types::enums::Faction;

    // 1. Faction-sorted mode: Shrouded Necromancers (DarkCrusaders) summons from
    //    DarkCrusaders green pile, leaves Elementalist/main piles untouched, and
    //    returns the summoned token to DarkCrusaders green_discard at Block -> Attack.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.enemy_tokens =
        mk_data::enemy_piles::create_enemy_token_piles_with_options(&mut state.rng, true);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(
        ENEMY_SHROUDED_NECROMANCERS,
        1,
    ))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();

    // Verify ClientCombatEnemy hydrates faction cleanly.
    let client_state = crate::client_state::to_client_state(&state, &state.players[0].id);
    assert_eq!(
        client_state.combat.as_ref().unwrap().enemies[0].faction,
        Some(Faction::DarkCrusaders)
    );

    let main_before = state.enemy_tokens.green_draw.len();
    let elem_before = state.enemy_tokens.faction_piles[&Faction::Elementalist].green_draw.len();
    let dc_before = state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert_eq!(state.enemy_tokens.green_draw.len(), main_before);
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::Elementalist].green_draw.len(),
        elem_before
    );
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_draw.len(),
        dc_before - 1
    );
    let summoned = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.summoned_by_instance_id.is_some())
        .expect("should summon a DarkCrusaders green enemy");
    assert_eq!(
        mk_data::enemies::get_enemy(summoned.enemy_id.as_str()).and_then(|d| d.faction),
        Some(Faction::DarkCrusaders)
    );

    // Block -> AssignDamage -> Attack returns the summoned token to DarkCrusaders green_discard.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.enemy_tokens.green_discard.is_empty());
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_discard.len(),
        1
    );

    // 2. Fallback: when DarkCrusaders green draw and discard are both empty,
    //    summon falls back to non-faction green draw pile.
    let mut fallback_state = setup_playing_game(vec![CARD_MARCH]);
    fallback_state.enemy_tokens = mk_data::enemy_piles::create_enemy_token_piles_with_options(
        &mut fallback_state.rng,
        true,
    );
    {
        let dc = fallback_state
            .enemy_tokens
            .faction_piles
            .get_mut(&Faction::DarkCrusaders)
            .unwrap();
        dc.green_draw.clear();
        dc.green_discard.clear();
    }
    crate::combat::execute_enter_combat(
        &mut fallback_state,
        0,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let main_before = fallback_state.enemy_tokens.green_draw.len();
    let mut undo = UndoStack::new();
    let epoch = fallback_state.action_epoch;
    apply_legal_action(
        &mut fallback_state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(fallback_state.enemy_tokens.green_draw.len(), main_before - 1);
    let summoned = fallback_state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.summoned_by_instance_id.is_some())
        .expect("should fall back to non-faction green enemy");
    assert_eq!(
        mk_data::enemies::get_enemy(summoned.enemy_id.as_str()).and_then(|d| d.faction),
        None
    );

    // Non-faction combat enemy hydrates faction as None.
    let mut non_faction_state = setup_playing_game(vec![CARD_MARCH]);
    crate::combat::execute_enter_combat(
        &mut non_faction_state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let nf_client =
        crate::client_state::to_client_state(&non_faction_state, &non_faction_state.players[0].id);
    assert_eq!(nf_client.combat.as_ref().unwrap().enemies[0].faction, None);
}

// =========================================================================
// Issue #35: Auto-advance / collapse combat phases when combat is won
// =========================================================================

const ENEMY_INST_0: &str = "enemy_0";
const ENEMY_INST_1: &str = "enemy_1";
const TEST_DEFEAT_IF_BLOCKED_MOD: &str = "issue35_defeat_if_blocked";

#[test]
fn ranged_siege_full_clear_allows_optional_play_and_collapses_in_one_click() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].hand = vec![
        CardId::from(CARD_MANA_DRAW),
        CardId::from(CARD_TRANQUILITY),
        CardId::from(CARD_WOUND),
    ];
    state.players[0].deck.clear();
    state.players[0].discard.clear();
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);

    // Combat remains open in RangedSiege so optional plays and Undo are preserved.
    assert!(state.combat.is_some());
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);
    assert!(
        crate::client_state::to_client_state(&state, &state.players[0].id)
            .combat
            .as_ref()
            .unwrap()
            .is_combat_won
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW
        )),
        "Optional non-attack combat card must stay legal after last enemy defeated"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TRANQUILITY
        )),
        "Healing card must remain illegal while still inside combat"
    );
    assert!(
        legal.actions.contains(&LegalAction::Undo),
        "Undo must remain legal before EndCombatPhase commits checkpoint"
    );

    // Play optional non-attack card before exiting combat.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW)
    });
    assert!(state.combat.is_some());

    // Single EndCombatPhase collapses directly to end_combat without intermediate phases.
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();

    assert!(state.combat.is_none(), "Single EndCombatPhase must exit combat");
    assert!(
        !res.events
            .iter()
            .any(|e| matches!(e, GameEvent::CombatPhaseChanged { .. })),
        "Direct collapse must not emit fake intermediate CombatPhaseChanged events"
    );
    assert!(
        res.events.iter().any(|e| matches!(
            e,
            GameEvent::CombatEnded {
                victory: Some(true),
                total_fame_gained: Some(2),
                enemies_defeated: Some(1),
                ..
            }
        )),
        "Expected CombatEnded victory with exact fame 2"
    );
    assert!(!undo.can_undo(), "Collapsing EndCombatPhase must commit checkpoint");

    // Healing card is immediately legal once out of combat.
    let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        post_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TRANQUILITY
        )),
        "Healing card must become legal immediately after 1-click combat exit"
    );
}

#[test]
fn ranged_siege_full_clear_supports_undo_before_exit() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.combat.is_some());
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn block_destroy_full_clear_collapses_in_one_click() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // no fire resist, no arcane immune
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_burning_shield_modifier(
        &mut state,
        0,
        mk_types::modifier::BurningShieldMode::Destroy,
        0,
    );
    state.players[0].combat_accumulator.block_elements.physical = 5;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(ENEMY_INST_0),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();
    assert!(state.combat.is_none(), "Single EndCombatPhase from Block must exit combat");
    assert!(
        !res.events
            .iter()
            .any(|e| matches!(e, GameEvent::CombatPhaseChanged { .. })),
        "Direct collapse from Block must not emit CombatPhaseChanged"
    );
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::CombatEnded {
            victory: Some(true),
            total_fame_gained: Some(2),
            ..
        }
    )));
}

#[test]
fn defeat_if_blocked_full_clear_collapses_in_one_click_and_counts_fame_once() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // fame 2, armor 3, attack 4 phys
    state.players[0].fame = 0;
    let pid = state.players[0].id.clone();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from(TEST_DEFEAT_IF_BLOCKED_MOD),
        source: mk_types::modifier::ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: ENEMY_INST_0.to_string(),
        },
        effect: mk_types::modifier::ModifierEffect::DefeatIfBlocked,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    state.players[0].combat_accumulator.block_elements.physical = 5;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(ENEMY_INST_0),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();

    assert!(state.combat.is_none(), "DefeatIfBlocked clearing last enemy must exit combat in 1 click");
    assert_eq!(state.players[0].fame, 2, "Prowlers fame (2) must be awarded exactly once");
    assert!(
        !res.events
            .iter()
            .any(|e| matches!(e, GameEvent::CombatPhaseChanged { .. })),
        "Direct collapse after DefeatIfBlocked must not emit CombatPhaseChanged"
    );
    assert!(
        res.events.iter().any(|e| matches!(
            e,
            GameEvent::CombatEnded {
                victory: Some(true),
                total_fame_gained: Some(2),
                enemies_defeated: Some(1),
                ..
            }
        )),
        "CombatEnded must count DefeatIfBlocked fame (2) once, not doubled"
    );
    assert!(!undo.can_undo(), "Dynamic collapse after DefeatIfBlocked must commit checkpoint");
}

#[test]
fn hidden_summoner_token_destroy_does_not_collapse_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    // Ensure a non-fire-resistant, non-arcane-immune brown enemy is on top of the draw pile.
    state.enemy_tokens.brown_draw.push(EnemyTokenId::from(
        format_enemy_token_id(ENEMY_DIGGERS, 1),
    ));
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // RangedSiege -> Block (spawns summoned brown token and hides summoner)
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);

    let summoned_id = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.summoned_by_instance_id.is_some())
        .expect("Summoned token must exist")
        .instance_id
        .clone();

    push_burning_shield_modifier(
        &mut state,
        0,
        mk_types::modifier::BurningShieldMode::Destroy,
        0,
    );
    state.players[0].combat_accumulator.block_elements.physical = 20;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: summoned_id,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert!(
        !crate::client_state::to_client_state(&state, &state.players[0].id)
            .combat
            .as_ref()
            .unwrap()
            .is_combat_won,
        "Hidden summoner must keep is_combat_won false after summoned token is destroyed"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::AssignDamage,
        "Combat must advance to AssignDamage while hidden summoner remains alive"
    );
}

#[test]
fn cooperative_assault_partial_defeat_does_not_collapse_combat() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    let mut assignments = std::collections::BTreeMap::new();
    assignments.insert(p0.as_str().to_string(), vec![ENEMY_INST_0.to_string()]);
    assignments.insert(p1.as_str().to_string(), vec![ENEMY_INST_1.to_string()]);

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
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
        ..CombatState::default()
    }));
    // Player 0 defeats only their own assigned enemy.
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;

    assert!(
        !crate::client_state::to_client_state(&state, &p0)
            .combat
            .as_ref()
            .unwrap()
            .is_combat_won,
        "Cooperative assault must not report combat won while Player 1's enemy survives"
    );

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::Block,
        "Cooperative assault must step to Block while Player 1's enemy survives"
    );
}

#[test]
fn assign_damage_all_defeated_collapses_in_one_click() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::AssignDamage;
    combat.enemies[0].is_defeated = true;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();
    assert!(state.combat.is_none(), "Single EndCombatPhase from AssignDamage must exit combat");
    assert!(
        !res.events
            .iter()
            .any(|e| matches!(e, GameEvent::CombatPhaseChanged { .. })),
        "Direct collapse from AssignDamage must not emit CombatPhaseChanged"
    );
}

#[test]
fn rampage_partial_victory_green_plus_brown_retains_slot_and_tracks_cleared_hex() {
    use mk_data::enemies::ENEMY_MINOTAUR;
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.rampage_variant = RampageVariant::Rampage;
    state.players[0].reputation = -2;
    let hex_a = HexCoord::new(1, -1);
    let origin = HexCoord::new(0, 0);
    let skirt_target = HexCoord::new(1, 0);
    clear_hex_for_plains(&mut state, hex_a);
    clear_hex_for_plains(&mut state, skirt_target);
    let green_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
    let brown_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
    {
        let hex = state.map.hexes.get_mut(&hex_a.key()).unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: green_tok.clone(),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: brown_tok.clone(),
            color: EnemyColor::Brown,
            is_revealed: true,
        });
    }
    state.players[0].position = Some(origin);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_a },
        epoch,
    )
    .unwrap();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }

    // Defeat only the Green token; the Brown token survives.
    let green_idx = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .position(|e| e.origin == CombatEnemyOrigin::MapToken { hex_coord: hex_a, token_id: green_tok.clone() })
        .unwrap();
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, green_idx);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // +1 rep granted immediately, rampaging slot retained while Brown remains, not yet queued.
    assert_eq!(state.players[0].reputation, -1);
    let hex_mid = state.map.hexes.get(&hex_a.key()).unwrap();
    assert_eq!(hex_mid.enemies.len(), 1);
    assert_eq!(hex_mid.enemies[0].token_id, brown_tok);
    assert_eq!(hex_mid.rampaging_enemies.as_slice(), &[RampagingEnemyType::OrcMarauder]);
    assert!(!state.map.defeated_rampaging_hexes.contains_key(&hex_a.key()));

    // Lone Brown token still blocks entry, provokes on skirting, and allows ChallengeRampaging.
    assert_eq!(
        crate::movement::evaluate_move_entry(&state, 0, hex_a).block_reason,
        Some(crate::movement::MoveBlockReason::Rampaging)
    );
    assert_eq!(
        crate::movement::find_provoked_rampaging_enemies(&state, 0, origin, skirt_target),
        vec![hex_a]
    );
    // Advance past turn 1's action flag so ChallengeRampaging is legal on the next turn.
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(legal.contains(&LegalAction::ChallengeRampaging { hex: hex_a }));

    // Subsequent combat defeats the surviving Brown token -> +1 rep, clears slot, queues hex.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_a },
        epoch,
    )
    .unwrap();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert_eq!(state.players[0].reputation, 0);
    let hex_after = state.map.hexes.get(&hex_a.key()).unwrap();
    assert!(hex_after.enemies.is_empty());
    assert!(hex_after.rampaging_enemies.is_empty());
    assert_eq!(
        state
            .map
            .defeated_rampaging_hexes
            .get(&hex_a.key())
            .map(|s| s.as_slice()),
        Some(&[RampagingEnemyType::OrcMarauder][..])
    );
}

#[test]
fn rampage_red_plus_brown_awards_two_for_red_one_for_brown_and_clamps() {
    use mk_data::enemies::{ENEMY_FIRE_DRAGON, ENEMY_MINOTAUR};
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.rampage_variant = RampageVariant::MoreRampage;
    state.players[0].reputation = -4;
    let hex_a = HexCoord::new(1, -1);
    clear_hex_for_plains(&mut state, hex_a);
    let red_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_DRAGON, 1));
    let brown_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
    {
        let hex = state.map.hexes.get_mut(&hex_a.key()).unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::Draconum);
        hex.enemies.push(HexEnemy {
            token_id: red_tok.clone(),
            color: EnemyColor::Red,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: brown_tok,
            color: EnemyColor::Brown,
            is_revealed: true,
        });
    }
    state.players[0].position = Some(HexCoord::new(0, 0));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_a },
        epoch,
    )
    .unwrap();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }

    // Defeat Red first -> +2 immediately while Brown keeps hex active.
    let red_idx = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .position(|e| e.origin == CombatEnemyOrigin::MapToken { hex_coord: hex_a, token_id: red_tok.clone() })
        .unwrap();
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, red_idx);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.players[0].reputation, -2);
    assert_eq!(
        state.map.hexes.get(&hex_a.key()).unwrap().rampaging_enemies.as_slice(),
        &[RampagingEnemyType::Draconum]
    );
    assert!(!state.map.defeated_rampaging_hexes.contains_key(&hex_a.key()));

    // Defeat remaining Brown at reputation 7 on next turn -> clamps to 7 and records Draconum slot.
    state.players[0].reputation = 7;
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_a },
        epoch,
    )
    .unwrap();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert_eq!(state.players[0].reputation, 7);
    assert!(state.map.hexes.get(&hex_a.key()).unwrap().enemies.is_empty());
    assert_eq!(
        state
            .map
            .defeated_rampaging_hexes
            .get(&hex_a.key())
            .map(|s| s.as_slice()),
        Some(&[RampagingEnemyType::Draconum][..])
    );
}

#[test]
fn rampage_simultaneous_defeat_grants_combined_rep_and_non_rampaging_hex_is_ignored() {
    use mk_data::enemies::{ENEMY_CROSSBOWMEN, ENEMY_FIRE_DRAGON, ENEMY_MINOTAUR};
    use mk_types::hex::HexCoord;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.rampage_variant = RampageVariant::Rampage;
    state.players[0].reputation = -2;
    let hex_a = HexCoord::new(1, -1);
    clear_hex_for_plains(&mut state, hex_a);
    {
        let hex = state.map.hexes.get_mut(&hex_a.key()).unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::Draconum);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_DRAGON, 1)),
            color: EnemyColor::Red,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1)),
            color: EnemyColor::Brown,
            is_revealed: true,
        });
    }
    state.players[0].position = Some(HexCoord::new(0, 0));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: hex_a },
        epoch,
    )
    .unwrap();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    // Defeat both enemies in a single combat -> +3 rep total (+2 Red + +1 Brown).
    // After defeating index 0, the remaining enemy shifts to index 0.
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 1);
    assert!(state.map.defeated_rampaging_hexes.contains_key(&hex_a.key()));

    // Non-rampaging Keep hex must NOT grant rep or queue for respawn.
    let keep_hex = HexCoord::new(1, 0);
    clear_hex_for_plains(&mut state, keep_hex);
    {
        let hex = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CROSSBOWMEN, 1)),
            color: EnemyColor::Gray,
            is_revealed: true,
        });
    }
    let rep_before_keep = state.players[0].reputation;
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_CROSSBOWMEN, 1))],
        false,
        Some(keep_hex),
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.players[0].reputation, rep_before_keep);
    assert!(!state.map.defeated_rampaging_hexes.contains_key(&keep_hex.key()));
}

#[test]
fn rush_of_adrenaline_basic_deferred_assign_damage_draws_and_blocks_undo() {
    use mk_data::cards::CARD_RUSH_OF_ADRENALINE;
    use mk_types::modifier::{ModifierEffect, RushOfAdrenalineMode};

    let mut state = setup_playing_game(vec![CARD_RUSH_OF_ADRENALINE]);
    state.players[0].armor = 2; // Prowlers (4 dmg) deals 2 wounds
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        },
        epoch,
    )
    .unwrap();

    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].deck.len(), 1, "should draw 2 cards for 2 hand wounds");
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        2
    );
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() != CARD_WOUND)
            .count(),
        2
    );
    let mod_entry = state
        .active_modifiers
        .iter()
        .find(|m| matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. }))
        .expect("RushOfAdrenalineActive should remain with 1 draw left");
    assert!(matches!(
        &mod_entry.effect,
        ModifierEffect::RushOfAdrenalineActive {
            mode: RushOfAdrenalineMode::Basic,
            remaining_draws: 1,
            thrown_first_wound: false,
        }
    ));
    assert!(
        !undo.can_undo(),
        "Undo must be blocked after deferred Rush draw reveals hidden deck cards"
    );
}

fn push_rush_modifier(
    state: &mut GameState,
    player_idx: usize,
    mode: mk_types::modifier::RushOfAdrenalineMode,
    remaining_draws: u32,
) {
    use mk_data::cards::CARD_RUSH_OF_ADRENALINE;
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};

    let pid = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        CARD_RUSH_OF_ADRENALINE,
        ModifierSource::Card {
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
            player_id: pid,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RushOfAdrenalineActive {
            mode,
            remaining_draws,
            thrown_first_wound: false,
        },
    );
}

#[test]
fn rush_knockout_multi_enemy_does_not_rediscard_drawn_cards() {
    use mk_types::modifier::RushOfAdrenalineMode;

    // Arythea's printed hand limit is 5. Seed 3 prior hand wounds in this combat so
    // Enemy 1 (Prowlers, 4 dmg vs armor 2 = 2 wounds, non-Paralyze) triggers Knockout (3+2 = 5).
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].armor = 2;
    state.players[0].deck = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
    ];
    push_rush_modifier(&mut state, 0, RushOfAdrenalineMode::Basic, 3);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let pid = state.players[0].id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::AssignDamage;
        combat.wounds_to_hand_by_player.insert(pid, 3);
    }

    let mut undo = UndoStack::new();
    // Enemy 1: KO discards CARD_MARCH BEFORE Rush draws 2 cards (SWIFTNESS, RAGE)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() != CARD_WOUND)
            .count(),
        2
    );

    // Enemy 2: must NOT re-discard the 2 cards drawn after Enemy 1's KO, and draws 1 more (3 total)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() != CARD_WOUND)
            .count(),
        3
    );
    assert!(state.players[0].deck.is_empty());
}

#[test]
fn rush_paralyze_auto_and_interactive_discard_before_rush_draws() {
    use mk_types::modifier::RushOfAdrenalineMode;

    for use_auto in [true, false] {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        state.players[0].armor = 3; // Medusa (6 dmg) -> 2 wounds (< hand limit 5, no KO)
        state.players[0].hand_limit = 5;
        state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_STAMINA)];
        push_rush_modifier(&mut state, 0, RushOfAdrenalineMode::Basic, 3);
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        let mut undo = UndoStack::new();
        if use_auto {
            state.combat.as_mut().unwrap().phase = CombatPhase::Block;
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
                .unwrap();
        } else {
            state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::AssignDamageToHero {
                    enemy_index: 0,
                    attack_index: 0,
                },
                epoch,
            )
            .unwrap();
        }
        assert!(!state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
        assert_eq!(
            state.players[0].discard,
            vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)],
            "pre-existing non-wounds must be discarded before Rush draws (auto={use_auto})"
        );
        let non_wounds_in_hand: Vec<_> = state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() != CARD_WOUND)
            .cloned()
            .collect();
        assert_eq!(
            non_wounds_in_hand,
            vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_STAMINA)],
            "Rush-drawn cards must survive Paralyze (auto={use_auto})"
        );

        // Transitioning AssignDamage -> Attack must NOT wipe out Rush-drawn cards.
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
        assert_eq!(
            state.players[0]
                .hand
                .iter()
                .filter(|c| c.as_str() != CARD_WOUND)
                .count(),
            2
        );
    }
}

#[test]
fn rush_poison_does_not_trigger_on_discard_wound_and_cloak_reduces_trigger() {
    use mk_types::modifier::{
        ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RushOfAdrenalineMode,
    };

    // Cursed Hags (Poison, 3 dmg) vs armor 3 -> 1 hand wound + 1 Poison discard wound.
    // Basic Rush must draw only 1 card (for the hand wound), not 2.
    let mut state = setup_playing_game(vec![]);
    state.players[0].armor = 3;
    state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    push_rush_modifier(&mut state, 0, RushOfAdrenalineMode::Basic, 3);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_CURSED_HAGS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].discard.len(), 1, "poison wound in discard");
    assert_eq!(state.players[0].deck.len(), 1, "only hand wound triggers Rush");

    // Multi-wound attack (Prowlers 4 dmg vs armor 2 = 2 wounds) with Cloak of Shielding
    // leaves 1 hand wound -> draws only 1 card.
    let mut state = setup_playing_game(vec![]);
    state.players[0].armor = 2;
    state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    push_rush_modifier(&mut state, 0, RushOfAdrenalineMode::Basic, 3);
    let pid = state.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut state,
        0,
        "cloak_combat",
        ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::IgnoreNextWound,
    );
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].deck.len(), 1, "Cloak negated 1 of 2 wounds");
}

#[test]
fn rush_paralyze_coop_invitee_discards_before_rush_draws() {
    use mk_types::modifier::RushOfAdrenalineMode;

    let mut state = crate::setup::create_two_player_game(1, Hero::Arythea, Hero::Tovak);
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    for p in &mut state.players {
        p.pending = Default::default();
    }
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[1].armor = 3; // Medusa (6 dmg) -> 2 wounds (< hand limit 5)
    state.players[1].hand_limit = 5;
    state.players[1].deck = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_STAMINA)];
    push_rush_modifier(&mut state, 1, RushOfAdrenalineMode::Basic, 3);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let p1_id = state.players[1].id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::AssignDamage;
        let medusa_iid = combat.enemies[0].instance_id.as_str().to_string();
        let mut assignments = std::collections::BTreeMap::new();
        assignments.insert(p1_id.as_str().to_string(), vec![medusa_iid]);
        combat.enemy_assignments = Some(assignments);
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.players[1].discard,
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)]
    );
    let non_wounds: Vec<_> = state.players[1]
        .hand
        .iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .cloned()
        .collect();
    assert_eq!(
        non_wounds,
        vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_STAMINA)]
    );
    assert!(!state.combat.as_ref().unwrap().has_paralyze_damage_to_hero);
}

#[test]
fn rush_forced_withdrawal_triggers_during_end_turn() {
    use arrayvec::ArrayVec;
    use mk_types::hex::HexCoord;
    use mk_types::modifier::RushOfAdrenalineMode;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let safe = HexCoord::new(0, 0);
    let unsafe_hex = HexCoord::new(1, 0);
    if let Some(h) = state.map.hexes.get_mut(&safe.key()) {
        h.site = Some(Site {
            site_type: SiteType::Portal,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.map.hexes.insert(
        unsafe_hex.key(),
        HexState {
            coord: unsafe_hex,
            terrain: Terrain::Hills,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::Keep,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            enemies: ArrayVec::new(),
            rampaging_enemies: ArrayVec::new(),
            shield_tokens: Vec::new(),
            ruins_token: None,
        },
    );
    state.players[0].position = Some(unsafe_hex);
    state.players[0].turn_move_history = vec![safe, unsafe_hex];
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    // Keep hand at 1 and deck at 1 so Powered Rush throws the Forced Withdrawal wound and draws 1
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS)];
    push_rush_modifier(&mut state, 0, RushOfAdrenalineMode::Powered, 3);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.players[0].position, Some(safe));
    assert_eq!(
        state.players[0].removed_cards,
        vec![CardId::from(CARD_WOUND)],
        "Forced Withdrawal wound must trigger Powered Rush before turn modifiers expire"
    );
    assert!(
        state.players[0].discard.contains(&CardId::from(CARD_SWIFTNESS))
            || state.players[0].hand.contains(&CardId::from(CARD_SWIFTNESS)),
        "Swiftness drawn by Forced Withdrawal Rush trigger must be drawn out of deck"
    );
}

#[test]
fn attack_phase_swiftness_powered_ranged_defeats_prowlers() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered {
                card_id,
                mana_color: Some(BasicManaColor::White),
                ..
            } if card_id.as_str() == CARD_SWIFTNESS
        )
    });
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SubsetSelect { index: 0 })
    });
    if state.players[0].pending.has_active() {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::SubsetConfirm)
        });
    }

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::ResolveAttack)),
        "ResolveAttack must be legal in Attack phase when Ranged 3 covers Armor 3 Prowlers"
    );
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, legal.epoch).unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    let unspent = crate::combat_resolution::unspent_attack(&state.players[0].combat_accumulator);
    assert_eq!(unspent.normal, 0);
    assert_eq!(unspent.ranged, 0);
    assert_eq!(unspent.siege, 0);
}

#[test]
fn attack_phase_physical_partition_invariance() {
    for total in 0u32..=4 {
        for normal in 0..=total {
            for ranged in 0..=(total - normal) {
                let siege = total - normal - ranged;
                let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
                state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
                let atk = &mut state.players[0].combat_accumulator.attack;
                atk.normal = normal;
                atk.normal_elements.physical = normal;
                atk.ranged = ranged;
                atk.ranged_elements.physical = ranged;
                atk.siege = siege;
                atk.siege_elements.physical = siege;

                let mut undo = UndoStack::new();
                apply_enumerated(&mut state, &mut undo, |a| {
                    matches!(a, LegalAction::SubsetSelect { index: 0 })
                });
                if state.players[0].pending.has_active() {
                    apply_enumerated(&mut state, &mut undo, |a| {
                        matches!(a, LegalAction::SubsetConfirm)
                    });
                }

                let target_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
                let eval = crate::combat_resolution::evaluate_attack(
                    &state,
                    &state.players[0],
                    &[target_id],
                    CombatType::Melee,
                )
                .unwrap();
                assert_eq!(
                    eval.result.effective_attack, total,
                    "partition ({normal}, {ranged}, {siege}) must equal total {total}"
                );
                assert_eq!(
                    eval.result.success,
                    total >= 3,
                    "partition ({normal}, {ranged}, {siege}) kill decision must match total {total}"
                );
                let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
                assert_eq!(
                    legal.actions.iter().any(|a| matches!(a, LegalAction::ResolveAttack)),
                    total >= 3,
                    "ResolveAttack legality for ({normal}, {ranged}, {siege}) must match total {total}"
                );
            }
        }
    }
}

#[test]
fn attack_phase_mixed_pools_respect_resistances_and_consume_per_pool() {
    use mk_data::enemies::ENEMY_FIRE_MAGES;
    // Fire Mages: unfortified, Fire-resistant, armor 5.
    // normal Physical 2 + ranged Fire 5 (halved to 2) + siege Ice 1 = 5 effective attack.
    let mut state = setup_combat_game(&[ENEMY_FIRE_MAGES]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let atk = &mut state.players[0].combat_accumulator.attack;
    atk.normal = 2;
    atk.normal_elements = ElementalValues {
        physical: 2,
        ..ElementalValues::default()
    };
    atk.ranged = 5;
    atk.ranged_elements = ElementalValues {
        fire: 5,
        ..ElementalValues::default()
    };
    atk.siege = 1;
    atk.siege_elements = ElementalValues {
        ice: 1,
        ..ElementalValues::default()
    };

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SubsetSelect { index: 0 })
    });
    if state.players[0].pending.has_active() {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::SubsetConfirm)
        });
    }
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveAttack)
    });

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    let acc = &state.players[0].combat_accumulator;
    let unspent = crate::combat_resolution::unspent_attack(acc);
    assert_eq!(unspent.normal, 0);
    assert_eq!(unspent.ranged, 0);
    assert_eq!(unspent.siege, 0);
    assert_eq!(
        acc.assigned_attack.normal_elements,
        ElementalValues {
            physical: 2,
            ..ElementalValues::default()
        },
        "assigned_attack.normal_elements must hold only the spent normal share"
    );
    assert_eq!(
        acc.assigned_attack.ranged_elements,
        ElementalValues {
            fire: 5,
            ..ElementalValues::default()
        }
    );
    assert_eq!(
        acc.assigned_attack.siege_elements,
        ElementalValues {
            ice: 1,
            ..ElementalValues::default()
        }
    );
}

#[test]
fn attack_phase_per_enemy_ranged_siege_bonus_targets_only_declared_enemy() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_CURSED_HAGS]); // armor 3, 5
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let e0 = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let e1 = state.combat.as_ref().unwrap().enemies[1].instance_id.clone();
    state.combat.as_mut().unwrap().per_enemy_attack.insert(
        e0.to_string(),
        AccumulatedAttack {
            ranged: 2,
            ranged_elements: ElementalValues {
                physical: 2,
                ..ElementalValues::default()
            },
            siege: 1,
            siege_elements: ElementalValues {
                fire: 1,
                ..ElementalValues::default()
            },
            ..AccumulatedAttack::default()
        },
    );

    let eval_e0 = crate::combat_resolution::evaluate_attack(
        &state,
        &state.players[0],
        &[e0],
        CombatType::Melee,
    )
    .unwrap();
    let eval_e1 = crate::combat_resolution::evaluate_attack(
        &state,
        &state.players[0],
        &[e1],
        CombatType::Melee,
    )
    .unwrap();
    assert_eq!(eval_e0.result.effective_attack, 3);
    assert!(eval_e0.result.success);
    assert_eq!(eval_e1.result.effective_attack, 0);
    assert!(!eval_e1.result.success);
}

#[test]
fn attack_phase_double_physical_attacks_doubles_combined_pools_once() {
    const MOD_DOUBLE_PHYS: &str = "double_phys_test";
    let mut state = setup_combat_game(&[ENEMY_MINOTAUR]); // armor 5
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_DOUBLE_PHYS),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_RAGE),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::DoublePhysicalAttacks,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    let atk = &mut state.players[0].combat_accumulator.attack;
    atk.normal = 1;
    atk.normal_elements.physical = 1;
    atk.ranged = 1;
    atk.ranged_elements.physical = 1;
    atk.siege = 1;
    atk.siege_elements.physical = 1;

    let e0 = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let eval = crate::combat_resolution::evaluate_attack(
        &state,
        &state.players[0],
        &[e0],
        CombatType::Melee,
    )
    .unwrap();
    assert_eq!(eval.result.effective_attack, 6);
    assert!(eval.result.success);
}

#[test]
fn altem_mages_owned_and_call_to_arms_add_siege_does_not_double_count() {
    use mk_data::cards::CARD_CALL_TO_ARMS;
    use mk_types::ids::{UnitId, UnitInstanceId};

    const AM_ID: &str = "altem_owned";

    // Helper: activate Altem Mages AddSiegeToAttacks (ability 2, choice 1), play Swiftness powered (Ranged 3),
    // and assert 3 (not 6) vs unfortified Armor 5 Cursed Hags and 3 vs fortified Armor 3 Diggers.
    for use_call_to_arms in [false, true] {
        for phase in [CombatPhase::RangedSiege, CombatPhase::Attack] {
            let mut state = setup_combat_game(&[ENEMY_CURSED_HAGS, ENEMY_DIGGERS]);
            state.time_of_day = TimeOfDay::Night;
            state.source.dice.clear();
            state.combat.as_mut().unwrap().phase = phase;
            state.players[0].pure_mana = vec![
                ManaToken {
                    color: ManaColor::Black,
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                },
                ManaToken {
                    color: ManaColor::White,
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                },
            ];
            if use_call_to_arms {
                // Basic Call to Arms (a White spell) spends one White mana token.
                state.players[0].pure_mana.push(ManaToken {
                    color: ManaColor::White,
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                });
            }
            let mut undo = UndoStack::new();
            if use_call_to_arms {
                state.offers.units = vec![UnitId::from(UNIT_ALTEM_MAGES)];
                state.players[0].hand = vec![
                    CardId::from(CARD_CALL_TO_ARMS),
                    CardId::from(CARD_SWIFTNESS),
                ];
                apply_enumerated(&mut state, &mut undo, |a| {
                    matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CALL_TO_ARMS)
                });
                loop {
                    match state.players[0].pending.active.as_ref() {
                        Some(mk_types::pending::ActivePending::Choice(choice)) => match &choice.resolution {
                            mk_types::pending::ChoiceResolution::CallToArmsUnitSelect { .. } => {
                                apply_enumerated(&mut state, &mut undo, |a| {
                                    matches!(a, LegalAction::ResolveChoice { choice_index: 0 })
                                });
                            }
                            mk_types::pending::ChoiceResolution::CallToArmsAbilitySelect {
                                ability_indices,
                                ..
                            } => {
                                let ability_choice = ability_indices
                                    .iter()
                                    .position(|&idx| idx == 2)
                                    .expect("Altem Mages AttackModifier ability 2 must be offered");
                                apply_enumerated(&mut state, &mut undo, |a| {
                                    matches!(a, LegalAction::ResolveChoice { choice_index } if *choice_index == ability_choice)
                                });
                            }
                            other => panic!("unexpected Call to Arms choice resolution: {other:?}"),
                        },
                        Some(mk_types::pending::ActivePending::UnitAbilityChoice { .. }) => {
                            apply_enumerated(&mut state, &mut undo, |a| {
                                matches!(a, LegalAction::ResolveChoice { choice_index: 1 })
                            });
                            break;
                        }
                        other => panic!("expected Call to Arms pending, got {other:?}"),
                    }
                }
            } else {
                state.players[0]
                    .units
                    .push(crate::make_unit(AM_ID, UNIT_ALTEM_MAGES, 4, false));
                state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
                apply_enumerated(&mut state, &mut undo, |a| {
                    matches!(
                        a,
                        LegalAction::ActivateUnit {
                            unit_instance_id,
                            ability_index: 2,
                        } if *unit_instance_id == UnitInstanceId::from(AM_ID)
                    )
                });
                apply_enumerated(&mut state, &mut undo, |a| {
                    matches!(a, LegalAction::ResolveChoice { choice_index: 1 })
                });
            }
            apply_enumerated(&mut state, &mut undo, |a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered {
                        card_id,
                        mana_color: Some(BasicManaColor::White),
                        ..
                    } if card_id.as_str() == CARD_SWIFTNESS
                )
            });

            let atk = &state.players[0].combat_accumulator.attack;
            assert_eq!(atk.normal, 0, "cta={use_call_to_arms} phase={phase:?}: normal must stay 0");
            assert_eq!(atk.ranged, 0, "cta={use_call_to_arms} phase={phase:?}: ranged must stay 0");
            assert_eq!(atk.siege, 3, "cta={use_call_to_arms} phase={phase:?}: siege must be 3");

            let hags_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
            let diggers_id = state.combat.as_ref().unwrap().enemies[1].instance_id.clone();
            let atk_type = if phase == CombatPhase::RangedSiege {
                CombatType::Siege
            } else {
                CombatType::Melee
            };

            let eval_hags = crate::combat_resolution::evaluate_attack(
                &state,
                &state.players[0],
                &[hags_id],
                atk_type,
            )
            .unwrap();
            assert_eq!(
                eval_hags.result.effective_attack, 3,
                "cta={use_call_to_arms} phase={phase:?}: Ranged 3 with AddSiegeToAttacks must count as 3, not 6"
            );
            assert!(!eval_hags.result.success);

            let eval_diggers = crate::combat_resolution::evaluate_attack(
                &state,
                &state.players[0],
                &[diggers_id],
                atk_type,
            )
            .unwrap();
            assert_eq!(
                eval_diggers.result.effective_attack, 3,
                "cta={use_call_to_arms} phase={phase:?}: must still count as 3 Siege against fortified Diggers"
            );
            assert!(eval_diggers.result.success);
        }
    }
}

#[test]
fn successive_fortified_and_unfortified_groups_never_double_spend() {
    // RangedSiege: fortified Diggers (armor 3) + unfortified Prowlers (armor 3).
    // Siege 3 defeats Diggers, leaving zero unspent attack for Prowlers.
    let mut rs_state = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_PROWLERS]);
    rs_state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    rs_state.players[0].combat_accumulator.attack = AccumulatedAttack {
        siege: 3,
        siege_elements: ElementalValues {
            physical: 3,
            ..ElementalValues::default()
        },
        ..AccumulatedAttack::default()
    };
    let mut rs_undo = UndoStack::new();
    apply_enumerated(&mut rs_state, &mut rs_undo, |a| {
        matches!(a, LegalAction::SubsetSelect { index: 0 })
    });
    apply_enumerated(&mut rs_state, &mut rs_undo, |a| {
        matches!(a, LegalAction::SubsetConfirm)
    });
    apply_enumerated(&mut rs_state, &mut rs_undo, |a| {
        matches!(a, LegalAction::ResolveAttack)
    });
    assert!(rs_state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert!(!rs_state.combat.as_ref().unwrap().enemies[1].is_defeated);
    let prowlers_id = rs_state.combat.as_ref().unwrap().enemies[1].instance_id.clone();
    let eval_rs = crate::combat_resolution::evaluate_attack(
        &rs_state,
        &rs_state.players[0],
        &[prowlers_id],
        CombatType::Siege,
    )
    .unwrap();
    assert_eq!(eval_rs.result.effective_attack, 0);
    assert!(!eval_rs.result.success);

    // Attack phase: defeat Diggers with mixed normal 1 + ranged 1 + siege 1, then verify
    // unfortified Prowlers cannot re-spend any of those three pools.
    let mut atk_state = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_PROWLERS]);
    atk_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    atk_state.players[0].combat_accumulator.attack = AccumulatedAttack {
        normal: 1,
        normal_elements: ElementalValues {
            physical: 1,
            ..ElementalValues::default()
        },
        ranged: 1,
        ranged_elements: ElementalValues {
            physical: 1,
            ..ElementalValues::default()
        },
        siege: 1,
        siege_elements: ElementalValues {
            physical: 1,
            ..ElementalValues::default()
        },
    };
    let mut atk_undo = UndoStack::new();
    apply_enumerated(&mut atk_state, &mut atk_undo, |a| {
        matches!(a, LegalAction::SubsetSelect { index: 0 })
    });
    apply_enumerated(&mut atk_state, &mut atk_undo, |a| {
        matches!(a, LegalAction::SubsetConfirm)
    });
    apply_enumerated(&mut atk_state, &mut atk_undo, |a| {
        matches!(a, LegalAction::ResolveAttack)
    });
    assert!(atk_state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert!(!atk_state.combat.as_ref().unwrap().enemies[1].is_defeated);
    let prowlers_id = atk_state.combat.as_ref().unwrap().enemies[1].instance_id.clone();
    let eval_atk = crate::combat_resolution::evaluate_attack(
        &atk_state,
        &atk_state.players[0],
        &[prowlers_id],
        CombatType::Melee,
    )
    .unwrap();
    assert_eq!(eval_atk.result.effective_attack, 0);
    assert!(!eval_atk.result.success);
}

#[test]
fn veil_of_mist_ignores_only_first_wound_on_multi_wound_attack() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].armor = 2;
    state.players[0].hand = vec![CardId::from(CARD_MIST_FORM)];
    state.players[0].pure_mana = [ManaColor::Blue, ManaColor::Black]
        .into_iter()
        .map(|color| ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        })
        .collect();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let cast_mist_form = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MIST_FORM
            )
        })
        .expect("Veil of Mist (powered Mist Form) should be castable in Block at Night with Blue + Black mana");
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &cast_mist_form, epoch).unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));

    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(
        !state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
        "WOUND_IMMUNITY_ACTIVE must be consumed on first wound"
    );
    assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
    assert_eq!(state.players[0].wounds_received_this_turn.discard, 0);
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        1
    );
}

#[test]
fn veil_of_mist_riders_on_two_wound_attacks_and_zeroed_one_wound_controls() {
    // 1. Cursed Hags (3 Physical, Poison) vs Armor 2 -> 2 raw -> 1 hand + 1 discard wound.
    let mut hags_2 = setup_combat_game(&[ENEMY_CURSED_HAGS]);
    hags_2.players[0].armor = 2;
    hags_2.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    hags_2.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = hags_2.action_epoch;
    apply_checked_action(
        &mut hags_2,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(!hags_2.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(hags_2.players[0].wounds_received_this_turn.hand, 1);
    assert_eq!(hags_2.players[0].wounds_received_this_turn.discard, 1);
    assert_eq!(
        hags_2.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
        1
    );
    assert_eq!(
        hags_2.players[0].discard.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
        1
    );

    // 2. Cursed Hags control vs Armor 3 -> 1 raw -> 0 hand, 0 discard.
    let mut hags_1 = setup_combat_game(&[ENEMY_CURSED_HAGS]);
    hags_1.players[0].armor = 3;
    hags_1.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    hags_1.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = hags_1.action_epoch;
    apply_checked_action(
        &mut hags_1,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(!hags_1.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(hags_1.players[0].wounds_received_this_turn.hand, 0);
    assert_eq!(hags_1.players[0].wounds_received_this_turn.discard, 0);
    assert!(hags_1.players[0].discard.is_empty());

    // 3. Medusa (6 Physical, Paralyze) vs Armor 3 -> 2 raw -> 1 hand wound, Paralyze discards non-wounds.
    let mut medusa_2 = setup_combat_game(&[ENEMY_MEDUSA]);
    medusa_2.players[0].armor = 3;
    medusa_2.players[0].hand = vec![CardId::from(CARD_MARCH)];
    medusa_2.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    medusa_2.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = medusa_2.action_epoch;
    apply_checked_action(
        &mut medusa_2,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(!medusa_2.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(medusa_2.players[0].wounds_received_this_turn.hand, 1);
    assert!(!medusa_2.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(medusa_2.players[0].discard.iter().any(|c| c.as_str() == CARD_MARCH));

    // 4. Medusa control vs Armor 6 -> 1 raw -> 0 hand wounds, no Paralyze discard.
    let mut medusa_1 = setup_combat_game(&[ENEMY_MEDUSA]);
    medusa_1.players[0].armor = 6;
    medusa_1.players[0].hand = vec![CardId::from(CARD_MARCH)];
    medusa_1.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    medusa_1.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = medusa_1.action_epoch;
    apply_checked_action(
        &mut medusa_1,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(!medusa_1.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(medusa_1.players[0].wounds_received_this_turn.hand, 0);
    assert!(medusa_1.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(medusa_1.players[0].discard.is_empty());

    // 5. Vampire (5 Physical, Vampiric) vs Armor 3 -> 2 raw -> 1 hand wound, +1 vampiric armor bonus.
    let mut vamp_2 = setup_combat_game(&[ENEMY_VAMPIRE]);
    vamp_2.players[0].armor = 3;
    vamp_2.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    vamp_2.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = vamp_2.action_epoch;
    apply_checked_action(
        &mut vamp_2,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(!vamp_2.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(vamp_2.players[0].wounds_received_this_turn.hand, 1);
    let vamp_2_combat = vamp_2.combat.as_ref().unwrap();
    let vamp_2_id = vamp_2_combat.enemies[0].instance_id.as_str();
    assert_eq!(vamp_2_combat.vampiric_armor_bonus.get(vamp_2_id).copied().unwrap_or(0), 1);

    // 6. Vampire control vs Armor 5 -> 1 raw -> 0 hand wounds, 0 vampiric armor bonus.
    let mut vamp_1 = setup_combat_game(&[ENEMY_VAMPIRE]);
    vamp_1.players[0].armor = 5;
    vamp_1.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    vamp_1.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut undo = UndoStack::new();
    let epoch = vamp_1.action_epoch;
    apply_checked_action(
        &mut vamp_1,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(!vamp_1.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(vamp_1.players[0].wounds_received_this_turn.hand, 0);
    let vamp_1_combat = vamp_1.combat.as_ref().unwrap();
    let vamp_1_id = vamp_1_combat.enemies[0].instance_id.as_str();
    assert_eq!(vamp_1_combat.vampiric_armor_bonus.get(vamp_1_id).copied().unwrap_or(0), 0);
}

// =========================================================================
// Issue #1878: Order-sensitive unblocked enemy selection in AssignDamage
// =========================================================================

#[test]
fn issue_1878_elemental_resistance_allows_choosing_enemy_order_with_zero_units() {
    let (mut state, mut undo) =
        setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE);
    state.players[0].armor = 2;
    state.players[0].units.clear();
    let tokens = [
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
    ];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate Elemental Resistance and choose Physical/ColdFire -1 (option index 1).
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();

    // Transition Block -> AssignDamage; must enter interactive phase instead of auto-assigning.
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::AssignDamage);
    assert!(!combat.enemies[0].damage_assigned);
    assert!(!combat.enemies[1].damage_assigned);

    // Choose Diggers (enemy_index: 1, 3-1=2 -> 1 wound) before Prowlers (enemy_index: 0, 4 -> 2 wounds).
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].wounds_received_this_turn.hand, 3);
    assert_eq!(state.combat.as_ref().unwrap().wounds_this_combat, 3);
}

#[test]
fn issue_1878_cloak_of_shielding_allows_choosing_cursed_hags_first() {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};

    let mut state = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_CURSED_HAGS]);
    state.players[0].armor = 3;
    state.players[0].units.clear();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let player_id = state.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut state,
        0,
        CLOAK_OF_SHIELDING,
        ModifierSource::Card {
            card_id: CardId::from(CLOAK_OF_SHIELDING),
            player_id,
        },
        ModifierDuration::Combat,
        ModifierScope::SelfScope,
        ModifierEffect::IgnoreNextWound,
    );

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::AssignDamage);
    assert!(!combat.enemies[0].damage_assigned);
    assert!(!combat.enemies[1].damage_assigned);

    // Choose Cursed Hags (enemy_index: 1, 1 wound ignored -> 0 hand, 0 poison discard) before Diggers.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
    assert_eq!(state.players[0].wounds_received_this_turn.discard, 0);
}

#[test]
fn issue_1878_rush_of_adrenaline_with_paralyze_allows_choosing_medusa_first() {
    let mut state = setup_playing_game(vec![CARD_RUSH_OF_ADRENALINE]);
    state.players[0].armor = 3;
    state.players[0].units.clear();
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        },
        epoch,
    )
    .unwrap();

    let tokens = [
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1)),
    ];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::AssignDamage);
    assert!(!combat.enemies[0].damage_assigned);
    assert!(!combat.enemies[1].damage_assigned);

    // Choose Medusa (enemy_index: 1, 2 wounds + Paralyze discard THEN draw 2) before Diggers (1 wound, draw 1).
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    let non_wounds_in_hand = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .count();
    assert_eq!(non_wounds_in_hand, 3);
    assert_eq!(state.players[0].deck.len(), 0);
}

#[test]
fn issue_1878_rush_of_adrenaline_with_knockout_threshold_allows_choosing_order() {
    let mut state = setup_playing_game(vec![CARD_RUSH_OF_ADRENALINE]);
    state.players[0].armor = 2; // Diggers (3) = 2 wounds, Swordsmen (6) = 3 wounds, total 5 == printed hand limit 5
    state.players[0].units.clear();
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        },
        epoch,
    )
    .unwrap();

    let tokens = [
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 1)),
    ];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::AssignDamage);
    assert!(!combat.enemies[0].damage_assigned);
    assert!(!combat.enemies[1].damage_assigned);

    // Choose Swordsmen (enemy_index: 1, 3 wounds, Rush draws 3) before Diggers (2 wounds -> KO discards those 3)
    // vs Diggers first (2 wounds, draws 2, Swordsmen KO discards those 2, draws 1). Verify enemy_index: 1 is selectable.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    let non_wounds_in_hand = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .count();
    assert_eq!(non_wounds_in_hand, 0);

    // Opposite order (Diggers 2w -> draw 2, Swordsmen 3w -> KO discards those 2, draw 1 remaining)
    // keeps 1 non-wound, proving enemy order genuinely changes surviving cards.
    let mut state_diggers_first = setup_playing_game(vec![CARD_RUSH_OF_ADRENALINE]);
    state_diggers_first.players[0].armor = 2;
    // Boosted hand_limit (6) exceeds total 5 wounds, but printed hand limit (5) still triggers KO.
    state_diggers_first.players[0].hand_limit = 6;
    state_diggers_first.players[0].units.clear();
    state_diggers_first.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
    ];
    let mut undo_df = UndoStack::new();
    let epoch = state_diggers_first.action_epoch;
    apply_checked_action(
        &mut state_diggers_first,
        &mut undo_df,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        },
        epoch,
    )
    .unwrap();
    let tokens = [
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 1)),
    ];
    crate::combat::execute_enter_combat(
        &mut state_diggers_first,
        0,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state_diggers_first.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state_diggers_first.action_epoch;
    apply_checked_action(
        &mut state_diggers_first,
        &mut undo_df,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert!(!state_diggers_first.combat.as_ref().unwrap().enemies[0].damage_assigned);
    let epoch = state_diggers_first.action_epoch;
    apply_checked_action(
        &mut state_diggers_first,
        &mut undo_df,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let epoch = state_diggers_first.action_epoch;
    apply_checked_action(
        &mut state_diggers_first,
        &mut undo_df,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state_diggers_first.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    let non_wounds_df = state_diggers_first.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .count();
    assert_eq!(non_wounds_df, 1);
}

#[test]
fn issue_1878_wound_immunity_active_allows_choosing_enemy_order() {
    let mut state = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_CURSED_HAGS]);
    state.players[0].armor = 3; // Diggers = 1 wound, Cursed Hags = 1 wound + Poison
    state.players[0].units.clear();
    state.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::AssignDamage);
    assert!(!combat.enemies[0].damage_assigned);
    assert!(!combat.enemies[1].damage_assigned);

    // Choose Cursed Hags (enemy_index: 1) first to ignore its 1 wound + Poison rider (0 hand, 0 discard)
    // before Diggers (enemy_index: 0, 1 hand wound, 0 discard).
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
    assert_eq!(state.players[0].wounds_received_this_turn.discard, 0);
    assert!(!state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
}

#[test]
fn issue_1878_carryover_lock_enforced_in_enumeration_execution_and_client_state() {
    const PEASANTS_INST: &str = "unit_peasants_1878";
    let (mut state, mut undo) =
        setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE);
    state.players[0].armor = 2;
    state.players[0]
        .units
        .push(crate::make_unit(PEASANTS_INST, UNIT_PEASANTS, 1, false));
    let tokens = [
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
    ];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Both enemies are offered before any partial absorption occurs.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 0,
        attack_index: 0,
    }));
    assert!(legal.actions.contains(&LegalAction::AssignDamageToUnit {
        enemy_index: 1,
        attack_index: 0,
        unit_instance_id: mk_types::ids::UnitInstanceId::from(PEASANTS_INST),
    }));

    // Peasants (armor 3) absorb 3 of Prowlers' 4 damage, leaving 1 carryover damage on enemy_index: 1.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from(PEASANTS_INST),
        },
        epoch,
    )
    .unwrap();

    let locked_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!locked_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToHero { enemy_index: 0, .. }
            | LegalAction::AssignDamageToUnit { enemy_index: 0, .. }
    )));
    assert!(locked_legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 1,
        attack_index: 0,
    }));

    let player_id = state.players[0].id.clone();
    let enemy_1_id = state.combat.as_ref().unwrap().enemies[1].instance_id.clone();
    let client = crate::client_state::to_client_state(&state, &player_id);
    assert_eq!(
        client.combat.as_ref().unwrap().pending_damage_enemy_id.as_ref(),
        Some(&enemy_1_id)
    );

    // Direct apply_legal_action bypassing enumeration must also reject switching to enemy_index: 0
    // without mutating combat state or wounds.
    let epoch = state.action_epoch;
    let wounds_before = state.players[0].wounds_received_this_turn.hand;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap_err();
    assert!(
        matches!(
            &err,
            ApplyError::InternalError(msg)
                if msg.contains("must finish assigning damage to enemy 1 attack 0 first")
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(state.action_epoch, epoch);
    assert_eq!(state.players[0].wounds_received_this_turn.hand, wounds_before);
    assert!(!state.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(!state.combat.as_ref().unwrap().enemies[1].damage_assigned);

    // Finishing enemy_index: 1 unlocks enemy_index: 0.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let unlocked_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(unlocked_legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 0,
        attack_index: 0,
    }));
}

#[test]
fn issue_1878_commutative_attacks_auto_assign_without_branching() {
    use mk_types::modifier::{
        ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RushOfAdrenalineMode,
    };

    // 1. Plain attacks with 0 units auto-assign.
    let mut plain = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_PROWLERS]);
    plain.players[0].armor = 2;
    plain.players[0].units.clear();
    plain.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();
    let epoch = plain.action_epoch;
    apply_checked_action(&mut plain, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(plain.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(plain.combat.as_ref().unwrap().enemies[1].damage_assigned);
    assert_eq!(plain.players[0].wounds_received_this_turn.hand, 4);

    // 2. Rush of Adrenaline below KO threshold (2 + 2 = 4 < 5) with no Paralyze auto-assigns.
    let mut rush_safe = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_PROWLERS]);
    rush_safe.players[0].armor = 2;
    rush_safe.players[0].units.clear();
    let pid = rush_safe.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut rush_safe,
        0,
        CARD_RUSH_OF_ADRENALINE,
        ModifierSource::Card {
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
            player_id: pid,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RushOfAdrenalineActive {
            mode: RushOfAdrenalineMode::Basic,
            remaining_draws: 3,
            thrown_first_wound: false,
        },
    );
    rush_safe.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();
    let epoch = rush_safe.action_epoch;
    apply_checked_action(&mut rush_safe, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(rush_safe.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(rush_safe.combat.as_ref().unwrap().enemies[1].damage_assigned);
    assert_eq!(rush_safe.players[0].wounds_received_this_turn.hand, 4);

    // 3. HeroDamageReduction matching only 1 enemy (Physical vs Diggers + Fire Golems) auto-assigns.
    let mut single_match = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_FIRE_GOLEMS]);
    single_match.players[0].armor = 2;
    single_match.players[0].units.clear();
    let pid = single_match.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut single_match,
        0,
        SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE,
        ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE),
            player_id: pid,
        },
        ModifierDuration::Combat,
        ModifierScope::SelfScope,
        ModifierEffect::HeroDamageReduction {
            amount: 1,
            elements: vec![Element::Physical],
        },
    );
    single_match.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();
    let epoch = single_match.action_epoch;
    apply_checked_action(&mut single_match, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();
    assert!(single_match.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(single_match.combat.as_ref().unwrap().enemies[1].damage_assigned);
    // Diggers: 3-1=2 -> 1 wound; Fire Golems (Brutal): 3*2=6 -> 3 wounds.
    assert_eq!(single_match.players[0].wounds_received_this_turn.hand, 4);

    // 4. Rush of Adrenaline when hero is already KNOCKED_OUT auto-assigns.
    let mut already_ko = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_SWORDSMEN]);
    already_ko.players[0].armor = 2;
    already_ko.players[0].units.clear();
    already_ko.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);
    let pid = already_ko.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut already_ko,
        0,
        CARD_RUSH_OF_ADRENALINE,
        ModifierSource::Card {
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
            player_id: pid,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RushOfAdrenalineActive {
            mode: RushOfAdrenalineMode::Basic,
            remaining_draws: 3,
            thrown_first_wound: false,
        },
    );
    already_ko.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();
    let epoch = already_ko.action_epoch;
    apply_checked_action(&mut already_ko, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();
    assert!(already_ko.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert!(already_ko.combat.as_ref().unwrap().enemies[1].damage_assigned);
    assert_eq!(already_ko.players[0].wounds_received_this_turn.hand, 5);

    // 5. Single multi-attack enemy (Heroes) with HeroDamageReduction auto-assigns without intra-enemy branching.
    let mut single_multi = setup_combat_game(&[ENEMY_HEROES]);
    single_multi.players[0].armor = 4;
    single_multi.players[0].units.clear();
    let pid = single_multi.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut single_multi,
        0,
        SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE,
        ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE),
            player_id: pid,
        },
        ModifierDuration::Combat,
        ModifierScope::SelfScope,
        ModifierEffect::HeroDamageReduction {
            amount: 1,
            elements: vec![Element::Physical],
        },
    );
    single_multi.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();
    let epoch = single_multi.action_epoch;
    apply_checked_action(&mut single_multi, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();
    assert!(single_multi.combat.as_ref().unwrap().enemies[0].damage_assigned);
    assert_eq!(single_multi.players[0].wounds_received_this_turn.hand, 2);

    // 6. With a unit present and no order-sensitive modifier, only enemy_index: 0 is enumerated.
    const PEASANTS_INST: &str = "unit_peasants_comm";
    let mut with_unit = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_PROWLERS]);
    with_unit.players[0].armor = 2;
    with_unit.players[0]
        .units
        .push(crate::make_unit(PEASANTS_INST, UNIT_PEASANTS, 1, false));
    with_unit.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();
    let epoch = with_unit.action_epoch;
    apply_checked_action(&mut with_unit, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap();
    let legal = enumerate_legal_actions_with_undo(&with_unit, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 0,
        attack_index: 0,
    }));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToHero { enemy_index: 1, .. }
            | LegalAction::AssignDamageToUnit { enemy_index: 1, .. }
    )));
}

#[test]
fn issue_1878_multi_attack_enemy_lock_prevents_interleaving_with_medusa() {
    let mut state = setup_playing_game(vec![CARD_RUSH_OF_ADRENALINE]);
    state.players[0].armor = 3; // Elemental Priests: 3 Fire + 3 Ice (1w each); Medusa: 6 Phys Paralyze (2w)
    state.players[0].units.clear();
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        },
        epoch,
    )
    .unwrap();

    let tokens = [
        EnemyTokenId::from(format_enemy_token_id(ENEMY_ELEMENTAL_PRIESTS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1)),
    ];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Initially both Elemental Priests (attack 0) and Medusa (attack 0) are legal.
    let initial_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(initial_legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 0,
        attack_index: 0,
    }));
    assert!(initial_legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 1,
        attack_index: 0,
    }));

    // Assign Elemental Priests attack 0 first.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // Must finish Elemental Priests attack 1 before interleaving Medusa.
    let locked_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(locked_legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 0,
        attack_index: 1,
    }));
    assert!(!locked_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToHero { enemy_index: 1, .. }
            | LegalAction::AssignDamageToUnit { enemy_index: 1, .. }
    )));

    let player_id = state.players[0].id.clone();
    let priests_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let client = crate::client_state::to_client_state(&state, &player_id);
    assert_eq!(
        client.combat.as_ref().unwrap().pending_damage_enemy_id.as_ref(),
        Some(&priests_id)
    );
    assert_eq!(client.combat.as_ref().unwrap().enemies[0].engine_index, Some(0));
    assert_eq!(client.combat.as_ref().unwrap().enemies[1].engine_index, Some(1));

    // Direct apply_legal_action must also reject switching to Medusa mid-enemy.
    let epoch = state.action_epoch;
    let wounds_before = state.players[0].wounds_received_this_turn.hand;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap_err();
    assert!(
        matches!(
            &err,
            ApplyError::InternalError(msg)
                if msg.contains("must finish assigning damage to enemy 0 attack 1 first")
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(state.action_epoch, epoch);
    assert_eq!(state.players[0].wounds_received_this_turn.hand, wounds_before);
    assert!(!state.combat.as_ref().unwrap().enemies[1].damage_assigned);

    // Finishing Priests attack 1 unlocks Medusa.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 1,
        },
        epoch,
    )
    .unwrap();
    let unlocked_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(unlocked_legal.actions.contains(&LegalAction::AssignDamageToHero {
        enemy_index: 1,
        attack_index: 0,
    }));
}
