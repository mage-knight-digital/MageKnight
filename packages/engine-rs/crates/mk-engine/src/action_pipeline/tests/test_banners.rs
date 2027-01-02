use super::*;
use mk_data::cards::{
    CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FEAR, CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_GLORY,
    CARD_BANNER_OF_PROTECTION, CARD_CALL_TO_ARMS, CARD_INTO_THE_HEAT, CARD_MARCH,
    CARD_SWORD_OF_JUSTICE, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_GARGOYLE, ENEMY_MEDUSA, ENEMY_MINOTAUR, ENEMY_MUMMY, ENEMY_ORC_SUMMONERS,
    ENEMY_PROWLERS, ENEMY_WOLF_RIDERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::units::{
    UNIT_ALTEM_GUARDIANS, UNIT_CATAPULTS, UNIT_FORESTERS, UNIT_HERBALIST, UNIT_ILLUSIONISTS,
    UNIT_PEASANTS, UNIT_SHOCKTROOPS, UNIT_SORCERERS, UNIT_UTEM_CROSSBOWMEN, UNIT_UTEM_SWORDSMEN,
};

// =========================================================================
// Step 2: UnitCombatBonus tests
// =========================================================================

fn setup_combat_with_unit_and_bonus(
    enemy_ids: &[&str],
    attack_bonus: i32,
    block_bonus: i32,
) -> (GameState, UndoStack) {
    use mk_types::modifier::*;
    use mk_types::ids::{ModifierId, UnitInstanceId};

    let mut state = setup_combat_game(enemy_ids);
    let undo = UndoStack::new();
    let pid = state.players[0].id.clone();

    // Add a peasants unit (Attack 2 Physical, Block 2 Physical)
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    // Add UnitCombatBonus modifier
    if attack_bonus != 0 || block_bonus != 0 {
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ucb_1"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BANNER_OF_GLORY),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::AllUnits,
            effect: ModifierEffect::UnitCombatBonus {
                attack_bonus,
                block_bonus,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
    }

    (state, undo)
}

#[test]
fn unit_combat_bonus_adds_to_attack() {
    let (mut state, mut undo) = setup_combat_with_unit_and_bonus(&[ENEMY_PROWLERS], 2, 0);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0, // Attack 2 Physical
        },
        epoch,
    )
    .unwrap();
    // Attack should be 2 (base) + 2 (bonus) = 4
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
}

#[test]
fn unit_combat_bonus_adds_to_block() {
    let (mut state, mut undo) = setup_combat_with_unit_and_bonus(&[ENEMY_PROWLERS], 0, 3);
    // Move to Block phase
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 1, // Block 2 Physical
        },
        epoch,
    )
    .unwrap();
    // Block should be 2 (base) + 3 (bonus) = 5
    assert_eq!(state.players[0].combat_accumulator.block, 5);
}

#[test]
fn unit_combat_bonus_no_modifier_baseline() {
    let (mut state, mut undo) = setup_combat_with_unit_and_bonus(&[ENEMY_PROWLERS], 0, 0);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0, // Attack 2 Physical
        },
        epoch,
    )
    .unwrap();
    // Just base value, no bonus
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
}

// =========================================================================
// Step 5: Banner assignment tests
// =========================================================================

fn setup_game_with_banner_and_unit() -> (GameState, UndoStack) {
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_COURAGE]);
    let undo = UndoStack::new();

    // Add a unit
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    (state, undo)
}

#[test]
fn assign_banner_moves_card_and_creates_attachment() {
    use mk_data::cards::CARD_BANNER_OF_COURAGE;

    let (mut state, mut undo) = setup_game_with_banner_and_unit();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: mk_types::ids::UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();

    // Card removed from hand and NOT pushed into recyclable play_area or discard
    assert!(state.players[0].hand.is_empty());
    assert!(
        state.players[0].play_area.is_empty(),
        "Assigned banner must stay out of play_area"
    );
    assert!(state.players[0].discard.is_empty());
    // Banner attachment created
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_BANNER_OF_COURAGE
    );
    assert_eq!(
        state.players[0].attached_banners[0]
            .unit_instance_id
            .as_str(),
        UNIT_INSTANCE_0
    );
    assert!(!state.players[0].attached_banners[0].is_used_this_round);

    // Undo restores the banner back to hand and removes the attachment
    let undo_epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, undo_epoch).unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_BANNER_OF_COURAGE)]);
    assert!(state.players[0].play_area.is_empty());
    assert!(state.players[0].attached_banners.is_empty());
}

#[test]
fn assign_banner_is_free_action() {
    let (mut state, mut undo) = setup_game_with_banner_and_unit();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        },
        epoch,
    )
    .unwrap();

    // HAS_TAKEN_ACTION_THIS_TURN should NOT be set
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
}

// =========================================================================
// Step 6: Banner of Courage tests
// =========================================================================

#[test]
fn banner_courage_readies_spent_unit() {
    let (mut state, mut undo) = setup_game_with_banner_and_unit();
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");

    // Manually attach banner and make unit spent
    state.players[0]
        .attached_banners
        .push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });
    state.players[0].units[0].state = UnitState::Spent;
    state.players[0].hand.clear(); // remove banner from hand

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerCourage {
            unit_instance_id: unit_iid.clone(),
        },
        epoch,
    )
    .unwrap();

    // Unit readied
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    // Banner marked as used
    assert!(state.players[0].attached_banners[0].is_used_this_round);
}

#[test]
fn banner_courage_cannot_use_twice() {
    let (mut state, _undo) = setup_game_with_banner_and_unit();
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");

    // Attach banner already used
    state.players[0]
        .attached_banners
        .push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: true, // already used
        });
    state.players[0].units[0].state = UnitState::Spent;
    state.players[0].hand.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerCourage {
            unit_instance_id: unit_iid,
        },
        epoch,
    );
    assert!(result.is_err());
}

#[test]
fn banner_courage_rejected_in_pve_and_pvp_combat() {
    use mk_types::ids::{PlayerId, UnitInstanceId};

    let unit_iid = UnitInstanceId::from("unit_0");
    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::AssignDamage,
        CombatPhase::Attack,
    ] {
        let (mut state, mut undo) = setup_game_with_banner_and_unit();
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });
        state.players[0].units[0].state = UnitState::Spent;
        state.players[0].hand.clear();
        state.combat = Some(Box::new(CombatState {
            phase,
            ..CombatState::default()
        }));

        let epoch = state.action_epoch;
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseBannerCourage {
                unit_instance_id: unit_iid.clone(),
            },
            epoch,
        )
        .unwrap_err();
        assert!(
            matches!(err, ApplyError::InternalError(_)),
            "Expected InternalError in PvE {phase:?}, got {err:?}"
        );
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert!(!state.players[0].attached_banners[0].is_used_this_round);
    }

    let (mut state, mut undo) = setup_game_with_banner_and_unit();
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.players[0].units[0].state = UnitState::Spent;
    state.players[0].hand.clear();
    let p0 = state.players[0].id.clone();
    state.pvp_combat = Some(Box::new(PvpCombatState {
        aggressor_id: p0.clone(),
        aggressor_idx: 0,
        defender_id: PlayerId::from("player_1"),
        defender_idx: 1,
        combat_hex_coord: mk_types::hex::HexCoord::new(0, 0),
        aggressor_origin: None,
        is_at_fortified_site: false,
        phase: PvpCombatPhase::Melee,
        sub_phase: PvpSubPhase::Block,
        current_attacker_id: Some(p0),
        defender_attendance: Some(PvpDefenderAttendance::Full),
        consecutive_passes: 0,
        pre_attendance_plunder_checked: true,
        pending_attack: None,
        swiftness_removed: false,
        current_attack_unit_ids: vec![],
        current_attack_unit_pools: Default::default(),
        current_block_unit_ids: vec![],
        current_attack_mana_spent: 0,
        last_block_reduced_to_zero_by: None,
        blocked_units_by_player: Default::default(),
        blocked_enemy_counts_by_player: Default::default(),
        possessed_attacks: Default::default(),
        deferred_melee_attacks: Default::default(),
        wounds_to_hand_by_player: Default::default(),
        non_enemy_wounds_to_hand_pre_attack: Default::default(),
    }));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerCourage {
            unit_instance_id: unit_iid,
        },
        epoch,
    )
    .unwrap_err();
    assert!(
        matches!(err, ApplyError::InternalError(_)),
        "Expected InternalError in PvP combat, got {err:?}"
    );
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert!(!state.players[0].attached_banners[0].is_used_this_round);
}

// =========================================================================
// Step 7: Banner of Fortitude tests
// =========================================================================

#[test]
fn fortitude_negates_unit_wound() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);

    // Add unit
    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    // Attach Banner of Fortitude
    state.players[0]
        .attached_banners
        .push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });

    // Try to negate wound
    let negated = try_negate_wound_with_fortitude(&mut state, 0, &unit_iid);
    assert!(negated);
    assert!(state.players[0].attached_banners[0].is_used_this_round);
}

#[test]
fn fortitude_only_negates_once() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    state.players[0]
        .attached_banners
        .push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });

    // First negate succeeds
    assert!(try_negate_wound_with_fortitude(&mut state, 0, &unit_iid));
    // Second negate fails
    assert!(!try_negate_wound_with_fortitude(&mut state, 0, &unit_iid));
}

#[test]
fn fortitude_no_banner_no_negate() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    let negated = try_negate_wound_with_fortitude(&mut state, 0, &unit_iid);
    assert!(!negated);
}

// =========================================================================
// Step 8: Banner of Fear tests
// =========================================================================

#[test]
fn banner_fear_cancels_attack_and_grants_fame() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let enemy_iid = CombatInstanceId::from("enemy_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    // Add unit
    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    // Attach Banner of Fear
    state.players[0]
        .attached_banners
        .push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FEAR),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });

    // Set to Block phase
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let initial_fame = state.players[0].fame;
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid.clone(),
            enemy_instance_id: enemy_iid.clone(),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // Unit becomes spent
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    // Banner is NOT marked as used this round (no once-per-round cap; spending the unit is the only cost)
    assert!(!state.players[0].attached_banners[0].is_used_this_round);
    // Enemy attack cancelled
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);
    // +1 fame
    assert_eq!(state.players[0].fame, initial_fame + 1);
}

#[test]
fn banner_fear_crossing_level_threshold_defers_armor_until_end_turn() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let prowlers_iid = CombatInstanceId::from("enemy_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_WOLF_RIDERS]);
    let mut undo = UndoStack::new();

    // Level 2 hero at 7 Fame (1 shy of Level 3 threshold 8).
    let l2_stats = mk_data::levels::get_level_stats(2);
    state.players[0].level = 2;
    state.players[0].armor = l2_stats.armor;
    state.players[0].hand_limit = l2_stats.hand_limit;
    state.players[0].command_tokens = l2_stats.command_slots;
    state.players[0].fame = 7;

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let hand_before = state.players[0].hand.len();

    let epoch = state.action_epoch;
    let fear_res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid,
            enemy_instance_id: prowlers_iid,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // Fame advances to 8 immediately, but level/armor/command_tokens stay at Level 2.
    assert_eq!(state.players[0].fame, 8);
    assert_eq!(state.players[0].level, 2);
    assert_eq!(state.players[0].armor, 2);
    assert_eq!(state.players[0].hand_limit, 5);
    assert_eq!(state.players[0].command_tokens, 1);
    assert!(state.players[0].pending.deferred.is_empty());
    assert!(!fear_res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::LevelUp { .. })));

    // Advance Block -> AssignDamage and take Wolf Riders' unblocked Attack 3.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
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

    // With Armor 2 (not premature Armor 3), Attack 3 deals 2 Wounds instead of 1.
    let wounds = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(state.players[0].hand.len(), hand_before + 2);
    assert_eq!(wounds, 2);
    assert_eq!(state.players[0].level, 2);
    assert_eq!(state.players[0].armor, 2);
    assert_eq!(state.players[0].command_tokens, 1);

    // Finish combat (AssignDamage -> Attack -> end combat) and end the turn.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());

    let epoch = state.action_epoch;
    let eot_res =
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(state.players[0].level, 3);
    assert_eq!(state.players[0].armor, 3);
    assert_eq!(state.players[0].hand_limit, 5);
    assert_eq!(state.players[0].command_tokens, 2);
    assert!(eot_res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::LevelUp { .. })));
}

// =========================================================================
// Banner of Glory — comprehensive behavioral tests
// =========================================================================

/// Helper: setup combat with a unit and banner of glory UnitCombatBonus modifier.
fn setup_glory_combat(attack_bonus: i32, block_bonus: i32) -> (GameState, UndoStack) {
    setup_combat_with_unit_and_bonus(&[ENEMY_PROWLERS], attack_bonus, block_bonus)
}

#[test]
fn glory_attack_bonus_stacks_with_base() {
    // Banner of Glory powered gives +1/+1 to all units.
    // Peasants have Attack 2 Physical → with +1 bonus → 3 total.
    let (mut state, mut undo) = setup_glory_combat(1, 1);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
}

#[test]
fn glory_block_bonus_stacks_with_base() {
    // Peasants Block 2 Physical → with +1 bonus → 3 total.
    let (mut state, mut undo) = setup_glory_combat(0, 1);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 1,
        },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 3);
}

#[test]
fn glory_both_attack_and_block_bonus() {
    // +2 attack, +3 block stacks.
    let (mut state, mut undo) = setup_combat_with_unit_and_bonus(&[ENEMY_PROWLERS], 2, 3);

    // Activate attack first
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4); // 2+2
}

#[test]
fn glory_multiple_modifiers_stack() {
    // Two separate UnitCombatBonus modifiers should stack.
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;
    let (mut state, mut undo) = setup_glory_combat(1, 0);
    let pid = state.players[0].id.clone();

    // Add a second bonus
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("ucb_2"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_INTO_THE_HEAT),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::AllUnits,
        effect: ModifierEffect::UnitCombatBonus {
            attack_bonus: 2,
            block_bonus: 0,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    ).unwrap();
    // 2 (base) + 1 (first) + 2 (second) = 5
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
}

#[test]
fn glory_bonus_applies_to_ranged_attack() {
    // UnitCombatBonus also applies to RangedAttack and SiegeAttack.
    // Utem Crossbowmen: Attack 3P, Block 3P, Ranged 2P (ability indices 0,1,2).
    use mk_types::modifier::*;
    use mk_types::ids::{ModifierId, UnitInstanceId};

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    let pid = state.players[0].id.clone();

    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_UTEM_CROSSBOWMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    // Add +2 attack bonus
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("ucb_r"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::AllUnits,
        effect: ModifierEffect::UnitCombatBonus {
            attack_bonus: 2,
            block_bonus: 0,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("unit_0"),
            ability_index: 2, // Ranged 2 Physical
        },
        epoch,
    ).unwrap();
    // 2 (base ranged) + 2 (bonus) = 4
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);
}

#[test]
fn glory_negative_bonus_floors_at_zero() {
    // If bonus is negative, attack/block shouldn't go below 0.
    let (mut state, mut undo) = setup_combat_with_unit_and_bonus(&[ENEMY_PROWLERS], -10, 0);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        },
        epoch,
    ).unwrap();
    // 2 - 10 = -8, clamped to 0
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
}

#[test]
fn glory_unit_block_bonus_adds_to_block_not_attack() {
    // UnitBlockBonus modifier should add to block only, not attack.
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    let pid = state.players[0].id.clone();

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

    // Add UnitBlockBonus (separate from UnitCombatBonus)
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("ubb_1"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BANNER_OF_PROTECTION),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::AllUnits,
        effect: ModifierEffect::UnitBlockBonus { amount: 3 },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // Activate block
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 1, // Block 2 Physical
        },
        epoch,
    ).unwrap();
    // Block: 2 (base) + 3 (UnitBlockBonus) = 5
    assert_eq!(state.players[0].combat_accumulator.block, 5);
}

#[test]
fn glory_unit_block_bonus_does_not_affect_attack() {
    // UnitBlockBonus should NOT affect attack.
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    let pid = state.players[0].id.clone();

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

    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("ubb_2"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BANNER_OF_PROTECTION),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::AllUnits,
        effect: ModifierEffect::UnitBlockBonus { amount: 5 },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0, // Attack 2 Physical (NOT block)
        },
        epoch,
    ).unwrap();
    // Attack should just be base 2 — no UnitBlockBonus applied to attack
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
}

// =========================================================================
// Banner of Fear — comprehensive tests
// =========================================================================

#[test]
fn banner_fear_unit_becomes_spent() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let enemy_iid = CombatInstanceId::from("enemy_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid,
            enemy_instance_id: enemy_iid,
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
}

#[test]
fn banner_fear_cannot_use_on_already_cancelled_attack() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let enemy_iid = CombatInstanceId::from("enemy_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Use fear once (succeeds)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid.clone(),
            enemy_instance_id: enemy_iid.clone(),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Attack is now cancelled
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);

    // Attack is now cancelled (and unit is spent) — a second attempt on the same attack should fail
    let epoch2 = state.action_epoch;
    let result = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid,
            enemy_instance_id: enemy_iid,
            attack_index: 0,
        },
        epoch2,
    );
    assert!(result.is_err());
}

#[test]
fn banner_fear_reusable_same_round_when_unit_readied() {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let enemy0 = CombatInstanceId::from("enemy_0");
    let enemy1 = CombatInstanceId::from("enemy_1");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let initial_fame = state.players[0].fame;

    // First use in Block phase succeeds, spends unit, and leaves is_used_this_round == false.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid.clone(),
            enemy_instance_id: enemy0.clone(),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert!(!state.players[0].attached_banners[0].is_used_this_round);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);
    assert_eq!(state.players[0].fame, initial_fame + 1);

    // Ready the same unit again in the same round (e.g. ReadyUnit / Banner of Courage).
    state.players[0].units[0].state = UnitState::Ready;

    // Legal actions must offer UseBannerFear for the second enemy attack in the same round.
    let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
    let second_action = LegalAction::UseBannerFear {
        unit_instance_id: unit_iid.clone(),
        enemy_instance_id: enemy1.clone(),
        attack_index: 0,
    };
    assert!(
        legal.actions.contains(&second_action),
        "UseBannerFear must be re-enumerated once the unit is readied in the same round"
    );

    // Second use succeeds in the same round!
    let epoch2 = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &second_action, epoch2).unwrap();
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert!(!state.players[0].attached_banners[0].is_used_this_round);
    assert!(state.combat.as_ref().unwrap().enemies[1].attacks_cancelled[0]);
    assert_eq!(state.players[0].fame, initial_fame + 2);
}

#[test]
fn banner_fear_multiple_enemies() {
    // Two enemies — cancel one attack from each using two different banners.
    let unit0 = mk_types::ids::UnitInstanceId::from("unit_0");
    let unit1 = mk_types::ids::UnitInstanceId::from("unit_1");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    let mut undo = UndoStack::new();

    // Two units
    for (i, uid) in [&unit0, &unit1].iter().enumerate() {
        state.players[0].units.push(PlayerUnit {
            instance_id: (*uid).clone(),
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FEAR),
            unit_instance_id: (*uid).clone(),
            is_used_this_round: false,
        });
        let _ = i;
    }
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Cancel prowlers attack with unit_0
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit0.clone(),
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Cancel diggers attack with unit_1
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit1.clone(),
            enemy_instance_id: CombatInstanceId::from("enemy_1"),
            attack_index: 0,
        },
        epoch,
    ).unwrap();

    // Both attacks cancelled
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);
    assert!(state.combat.as_ref().unwrap().enemies[1].attacks_cancelled[0]);
    // Both units spent
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert_eq!(state.players[0].units[1].state, UnitState::Spent);
    // +2 fame total
    assert_eq!(state.players[0].fame, 2);
}

#[test]
fn banner_fear_not_enumerated_outside_block_phase() {
    // UseBannerFear should NOT appear in legal actions during RangedSiege phase.
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    // Phase is RangedSiege (default), not Block
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::RangedSiege
    );

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_fear = actions.actions.iter().any(|a| matches!(a, LegalAction::UseBannerFear { .. }));
    assert!(!has_fear, "UseBannerFear should not be available during RangedSiege phase");
}

#[test]
fn banner_fear_enumerated_in_block_phase() {
    // UseBannerFear SHOULD appear in legal actions during Block phase.
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    // Move to Block phase
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_fear = actions.actions.iter().any(|a| matches!(a, LegalAction::UseBannerFear { .. }));
    assert!(has_fear, "UseBannerFear should be available during Block phase");
}

#[test]
fn banner_fear_wounded_ready_unit_rejected_in_pve() {
    const UNIT_0: &str = "unit_0";
    const ENEMY_0: &str = "enemy_0";

    let unit_iid = mk_types::ids::UnitInstanceId::from(UNIT_0);
    let enemy_iid = CombatInstanceId::from(ENEMY_0);
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    // Wounded Ready unit (e.g. after round reset) must not be usable for Banner of Fear.
    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].fame = 0;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::UseBannerFear { .. })),
        "Wounded Ready unit must not enumerate UseBannerFear in PvE"
    );

    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid.clone(),
            enemy_instance_id: enemy_iid.clone(),
            attack_index: 0,
        },
        epoch,
    );
    assert!(
        res.is_err(),
        "Direct UseBannerFear with wounded Ready unit must return Err in PvE"
    );
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert!(!state.players[0].attached_banners[0].is_used_this_round);
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);
    assert_eq!(state.players[0].fame, 0);

    // Spent unwounded unit must also be rejected by apply_legal_action.
    state.players[0].units[0].wounded = false;
    state.players[0].units[0].state = UnitState::Spent;
    let epoch2 = state.action_epoch;
    let spent_res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid,
            enemy_instance_id: enemy_iid,
            attack_index: 0,
        },
        epoch2,
    );
    assert!(
        spent_res.is_err(),
        "Direct UseBannerFear with Spent unit must return Err in PvE"
    );
    assert!(!state.players[0].attached_banners[0].is_used_this_round);
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);
    assert_eq!(state.players[0].fame, 0);
}

#[test]
fn banner_fear_hidden_summoner_not_targetable_in_block_phase() {
    const UNIT_0: &str = "unit_0";
    const ENEMY_0: &str = "enemy_0";

    let unit_iid = mk_types::ids::UnitInstanceId::from(UNIT_0);
    let mut state = setup_combat_game(&[ENEMY_ORC_SUMMONERS]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.players[0].fame = 0;

    // Seed brown pile deterministically with a non-Arcane-Immune enemy (Minotaur).
    state.enemy_tokens.brown_draw = vec![mk_types::ids::EnemyTokenId::from(
        format_enemy_token_id(ENEMY_MINOTAUR, 1),
    )];

    // Advance RangedSiege -> Block so resolve_summons hides Orc Summoners and spawns the summoned enemy.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let summoned_id = {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.phase, CombatPhase::Block);
        assert_eq!(combat.enemies.len(), 2);
        assert!(combat.enemies[0].is_summoner_hidden);
        assert_eq!(combat.enemies[0].instance_id.as_str(), ENEMY_0);
        assert_eq!(combat.enemies[1].enemy_id.as_str(), ENEMY_MINOTAUR);
        combat.enemies[1].instance_id.clone()
    };

    // Legal actions must NOT target the hidden summoner (enemy_0), only the summoned enemy.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseBannerFear { enemy_instance_id, .. }
            if enemy_instance_id.as_str() == ENEMY_0
        )),
        "Banner of Fear must not enumerate hidden summoner enemy_0 during Block phase"
    );
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseBannerFear { enemy_instance_id, .. }
            if *enemy_instance_id == summoned_id
        )),
        "Banner of Fear should still enumerate the summoned monster"
    );

    // Direct apply_legal_action on the hidden summoner must return Err and leave state untouched.
    let epoch2 = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid.clone(),
            enemy_instance_id: CombatInstanceId::from(ENEMY_0),
            attack_index: 0,
        },
        epoch2,
    );
    assert!(
        res.is_err(),
        "Direct UseBannerFear on hidden summoner must return Err"
    );
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert!(!state.players[0].attached_banners[0].is_used_this_round);
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);
    assert_eq!(state.players[0].fame, 0);

    // Enemy whose attacks are already skipped (e.g. Chill/Whirlwind) must not be targetable.
    {
        let mut skipped_state = state.clone();
        let mut skipped_undo = UndoStack::new();
        let pid = skipped_state.players[0].id.clone();
        skipped_state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("test_skip_attack"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from(CARD_BANNER_OF_FEAR),
                player_id: pid.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::OneEnemy {
                enemy_id: summoned_id.as_str().to_string(),
            },
            effect: mk_types::modifier::ModifierEffect::EnemySkipAttack,
            created_at_round: skipped_state.round,
            created_by_player_id: pid,
        });
        let skipped_legal = enumerate_legal_actions_with_undo(&skipped_state, 0, &skipped_undo);
        assert!(
            !skipped_legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::UseBannerFear { .. })),
            "Banner of Fear must not enumerate enemies with EnemySkipAttack"
        );
        let epoch_skip = skipped_state.action_epoch;
        let skip_res = apply_legal_action(
            &mut skipped_state,
            &mut skipped_undo,
            0,
            &LegalAction::UseBannerFear {
                unit_instance_id: unit_iid.clone(),
                enemy_instance_id: summoned_id.clone(),
                attack_index: 0,
            },
            epoch_skip,
        );
        assert!(
            skip_res.is_err(),
            "Direct UseBannerFear on attack-skipped enemy must return Err"
        );
    }

    // Defeated enemy must also be rejected by apply_legal_action.
    state.combat.as_mut().unwrap().enemies[1].is_defeated = true;
    let epoch3 = state.action_epoch;
    let defeated_res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid,
            enemy_instance_id: summoned_id,
            attack_index: 0,
        },
        epoch3,
    );
    assert!(
        defeated_res.is_err(),
        "Direct UseBannerFear on defeated enemy must return Err"
    );
    assert_eq!(state.players[0].fame, 0);
}

// =========================================================================
// Banner of Fortitude — damage interaction tests
// =========================================================================

/// Helper to create a combat state with a unit that has fortitude attached,
/// facing a specific enemy, and assign damage to the unit.
fn fortitude_damage_test(
    enemy_id: &str,
    enemy_attack_index: usize,
) -> (GameState, bool) {
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[enemy_id]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });

    // Move to AssignDamage phase
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let epoch = state.action_epoch;
    let _ = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: enemy_attack_index,
            unit_instance_id: unit_iid,
        },
        epoch,
    );

    let is_wounded = state.players[0].units.get(0).map(|u| u.wounded).unwrap_or(true);

    (state, is_wounded)
}

#[test]
fn fortitude_prevents_wound_from_damage_assignment() {
    // Prowlers: Attack 4 Physical, no abilities.
    // Peasants: Level 1, armor 3. Damage 4 > armor 3, so wound.
    // Fortitude prevents the wound.
    let (state, is_wounded) = fortitude_damage_test(ENEMY_PROWLERS, 0);

    // Unit survives AND is NOT wounded (fortitude negated)
    assert!(!is_wounded);
    assert_eq!(state.players[0].units.len(), 1);
    // Banner is used
    assert!(state.players[0].attached_banners[0].is_used_this_round);
}

#[test]
fn fortitude_prevents_wound_only_once_per_round() {
    // First combat: Fortitude prevents the wound on Peasants (3 of 4 absorbed, 1 carries over),
    // and locks Peasants out for the rest of that combat.
    // Second combat in the same round: combat lockout clears, but Fortitude is still spent,
    // so the wound goes through.
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });

    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    // First combat — fortitude prevents the wound, 1 leftover damage goes to hero
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_iid.clone(),
        },
        epoch,
    ).unwrap();
    assert!(!state.players[0].units[0].wounded); // prevented
    assert!(state.players[0].attached_banners[0].is_used_this_round);
    assert!(state.players[0].units[0].used_resistance_this_combat);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    ).unwrap();
    // End AssignDamage -> Attack -> end combat (resets combat lockout, keeps Fortitude used this round)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());
    assert!(!state.players[0].units[0].used_resistance_this_combat);
    assert!(state.players[0].attached_banners[0].is_used_this_round);

    // Second combat in the same round — fortitude already used, wound goes through
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_2"))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_iid.clone(),
        },
        epoch,
    ).unwrap();
    assert!(state.players[0].units[0].wounded); // wound goes through
}

#[test]
fn fortitude_does_not_prevent_unit_destruction() {
    // When fortitude is already used this round, Paralyze destroys the unit.
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_MEDUSA]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: true,
    });

    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let epoch = state.action_epoch;
    let _ = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_iid,
        },
        epoch,
    );

    // Unit is destroyed (removed) — spent fortitude cannot prevent destruction
    assert!(state.players[0].units.is_empty());
}

#[test]
fn fortitude_without_banner_unit_gets_wounded() {
    // No banner attached — unit takes wound normally.
    let unit_iid = mk_types::ids::UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();

    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    // No banner attached!
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_iid,
        },
        epoch,
    ).unwrap();
    // Unit is wounded normally
    assert!(state.players[0].units[0].wounded);
}

// =========================================================================
// Combat Hook: FamePerEnemyDefeated (Sword of Justice)
// =========================================================================

fn add_fame_per_enemy_modifier(state: &mut GameState, player_idx: usize, fame: u32, exclude_summoned: bool) {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("fame_per_enemy"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWORD_OF_JUSTICE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::FamePerEnemyDefeated { fame_per_enemy: fame, exclude_summoned },
        created_at_round: 1,
        created_by_player_id: pid,
    });
}

#[test]
fn fame_per_enemy_bonus_on_single_defeat() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // fame 2
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    add_fame_per_enemy_modifier(&mut state, 0, 1, false);

    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // Base fame 2 + bonus 1 = 3
    assert_eq!(state.players[0].fame, 3);
}

#[test]
fn fame_per_enemy_bonus_on_multiple_defeats() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]); // each fame 2
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    add_fame_per_enemy_modifier(&mut state, 0, 1, false);

    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 2);

    // Base fame 4 (2*2) + bonus 2 (1*2) = 6
    assert_eq!(state.players[0].fame, 6);
}

#[test]
fn fame_per_enemy_excludes_summoned_when_flagged() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    // Mark second enemy as summoned
    state.combat.as_mut().unwrap().enemies[1].summoned_by_instance_id =
        Some(mk_types::ids::CombatInstanceId::from("enemy_0"));
    add_fame_per_enemy_modifier(&mut state, 0, 2, true); // exclude_summoned=true

    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 2);

    // Base fame 2 (only non-summoned prowler) + bonus 2 (2*1 non-summoned) = 4
    assert_eq!(state.players[0].fame, 4);
}

#[test]
fn fame_per_enemy_includes_summoned_when_not_flagged() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.combat.as_mut().unwrap().enemies[1].summoned_by_instance_id =
        Some(mk_types::ids::CombatInstanceId::from("enemy_0"));
    add_fame_per_enemy_modifier(&mut state, 0, 2, false); // exclude_summoned=false

    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 2);

    // Base fame 2 (summoned gives 0) + bonus 4 (2*2 — both count even summoned) = 6
    assert_eq!(state.players[0].fame, 6);
}

// =========================================================================
// Cross-system edge case: Unit death / disband + Banner attachment cleanup
// =========================================================================

/// Unit destroyed in combat detaches its banners, moves them to discard,
/// clears Bonds of Loyalty if matching, and leaves other units' banners intact.
#[test]
fn unit_destroyed_in_combat_detaches_banner_to_discard() {
    use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_GLORY};
    use mk_types::ids::UnitInstanceId;

    let destroyed_iid = UnitInstanceId::from(UNIT_INSTANCE_0);
    let survivor_iid = UnitInstanceId::from(UNIT_INSTANCE_1);
    // Use medusa: attack 6 Melee Physical, Paralyze (> Peasants armor 3)
    let mut state = setup_combat_game(&[ENEMY_MEDUSA]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(destroyed_iid.clone());

    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: destroyed_iid.clone(),
        is_used_this_round: false,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: survivor_iid.clone(),
        is_used_this_round: false,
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
            unit_instance_id: destroyed_iid,
        },
        epoch,
    )
    .unwrap();

    // Destroyed unit removed; survivor remains
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].instance_id, survivor_iid);
    assert_eq!(state.players[0].bonds_of_loyalty_unit_instance_id, None);
    // Destroyed unit's banner detached to discard; survivor's banner remains attached
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].unit_instance_id,
        survivor_iid
    );
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_BANNER_OF_GLORY
    );
    assert_eq!(
        state.players[0].discard,
        vec![CardId::from(CARD_BANNER_OF_COURAGE)],
        "Destroyed unit's banner should return to discard pile"
    );
}

/// Unit disbanded via ResolveUnitMaintenance cleans up attached_banners and moves banner to discard.
#[test]
fn unit_disbanded_cleans_up_banner_attachment() {
    use mk_data::cards::CARD_BANNER_OF_COURAGE;
    use mk_types::ids::UnitInstanceId;
    use mk_types::pending::{ActivePending, UnitMaintenanceEntry};

    let unit_iid = UnitInstanceId::from(UNIT_INSTANCE_0);
    let mut state = setup_playing_game(vec![CARD_MARCH]);

    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));

    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });

    let mut entries = arrayvec::ArrayVec::new();
    entries.push(UnitMaintenanceEntry {
        unit_instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
    });
    state.players[0].pending.active = Some(ActivePending::UnitMaintenance(entries));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveUnitMaintenance {
            unit_instance_id: unit_iid,
            keep_unit: false,
            crystal_color: None,
            new_mana_token_color: None,
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].units.is_empty());
    assert!(
        state.players[0].attached_banners.is_empty(),
        "Disband should clean up attached_banners"
    );
    assert_eq!(
        state.players[0].discard,
        vec![CardId::from(CARD_BANNER_OF_COURAGE)],
        "Disbanded unit's banner should return to discard pile"
    );
}

/// Wounded units cannot be assigned damage in combat (enforced before banner intercept).
#[test]
fn fortitude_cannot_prevent_destruction_of_already_wounded_unit() {
    use mk_types::ids::UnitInstanceId;

    let unit_iid = UnitInstanceId::from("unit_0");
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // attack 4 Melee Physical (> Peasants armor 3)
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    // Level-1 already-wounded unit with banner of fortitude attached
    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: true, // already wounded → ineligible for damage assignment
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false, // unused, available
    });

    // Manual damage assignment to an already-wounded unit is rejected
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_iid.clone(),
        },
        epoch,
    );
    assert!(res.is_err(), "Already-wounded unit must not accept damage assignment");

    // Unit stays intact and fortitude attachment remains intact and unused
    assert!(
        state.players[0].units.iter().any(|u| u.instance_id == unit_iid),
        "Rejected assignment should leave unit intact"
    );
    assert!(
        state.players[0].attached_banners.iter().any(|b| {
            b.unit_instance_id == unit_iid
                && b.banner_id.as_str() == CARD_BANNER_OF_FORTITUDE
                && !b.is_used_this_round
        }),
        "Fortitude attachment should remain intact and unused when assignment is rejected"
    );
}

#[test]
fn fortitude_negates_poison_wounds() {
    // Mummy: Attack 4 Physical, Poison (> Peasants armor 3).
    // Official FAQ: Banner of Fortitude ignores the wound AND the Poison effect.
    let (state, is_wounded) = fortitude_damage_test(ENEMY_MUMMY, 0);
    assert!(!is_wounded);
    assert_eq!(state.players[0].units.len(), 1);
    assert!(!state.players[0].units[0].poisoned);
    assert_eq!(state.players[0].units[0].wound_count(), 0);
    assert!(state.players[0].attached_banners[0].is_used_this_round);
}

#[test]
fn fortitude_negates_paralyze_destruction_on_unwounded_unit() {
    // Medusa: Attack 6 Physical, Paralyze.
    // Official FAQ: Banner of Fortitude ignores the wound AND the Paralyze destruction.
    let (state, is_wounded) = fortitude_damage_test(ENEMY_MEDUSA, 0);
    assert!(!is_wounded);
    assert_eq!(state.players[0].units.len(), 1);
    assert!(state.players[0].attached_banners[0].is_used_this_round);
}

// =========================================================================
// Printed Banner of Glory rules (#1368)
// =========================================================================

const UNIT_INSTANCE_0: &str = "unit_0";
const UNIT_INSTANCE_1: &str = "unit_1";
const MOD_ONE_UNIT_ARMOR: &str = "mod_one_unit_armor";

fn push_mana_token(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

#[test]
fn banner_of_glory_powered_applies_printed_bonuses_and_fame() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let play_res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    let played_desc = play_res.events.iter().find_map(|e| match e {
        mk_types::events::GameEvent::CardPlayed {
            effect_description, ..
        } => effect_description.as_deref(),
        _ => None,
    });
    assert_eq!(
        played_desc,
        Some("Units +1 Attack/+1 Block, Units +1 Armor, +1 Fame per Unit that attacks or blocks")
    );

    // AssignDamage: Prowlers deals 4 damage vs Peasants base armor 3 + 1 (Banner of Glory) = 4.
    // Non-resistant Peasants is wounded, and +1 Armor absorbs all 4 damage with 0 leftover.
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let epoch = state.action_epoch;
    let dmg_res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(
        state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "Powered Banner of Glory +1 Armor should let Peasants (base 3 -> 4) absorb all 4 damage with 0 carryover"
    );
    assert!(dmg_res.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned {
            damage: 4,
            wounds: 1,
            ..
        }
    )));

    // Heal Peasants to verify Attack phase bonus: base Attack 2 + 1 (Banner of Glory) = 3, and +1 Fame on attack
    state.players[0].units[0].wounded = false;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);

    // Defeating Prowlers (fame 2) should NOT add FamePerEnemyDefeated bonus
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 3);
}

#[test]
fn banner_of_glory_powered_awards_fame_once_per_distinct_unit_and_persists_through_turn() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::UnitInstanceId;
    use mk_types::modifier::ModifierEffect;

    // Play powered Banner of Glory outside combat first to verify Turn duration carries into combat.
    let mut state = setup_playing_game(vec![CARD_BANNER_OF_GLORY, CARD_MARCH]);
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();

    // Enter combat in Block phase.
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // unit_0 blocks: +1 block (2+1=3) and +1 Fame.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 3);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);

    // Ready unit_0 mid-turn and attack in Attack phase: still gets +1 attack, NO second powered Fame.
    state.players[0].units[0].state = UnitState::Ready;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].fame, 1, "Same unit readied mid-turn must not double-count powered Glory Fame");
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);

    // unit_1 attacks for the first time: +1 attack (3 -> 6) and +1 Fame (1 -> 2).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_1),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);

    // End combat 1: all three Turn-duration Glory modifiers must survive end_combat.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::UnitCombatBonus {
            attack_bonus: 1,
            block_bonus: 1
        }
    )));
    assert!(state
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::UnitArmorBonus { amount: 1 })));
    assert!(state
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::BannerGloryFameTracking { .. })));
    assert_eq!(state.players[0].units_attacked_or_blocked_this_turn.len(), 2);

    // Enter a second combat in the same turn before EndTurn: +1 Attack and +1 Block must
    // still apply, while already-credited unit_0 must not earn duplicate powered Fame.
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.players[0].units[0].state = UnitState::Ready;
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 3);
    assert_eq!(state.players[0].fame, 2);

    state.players[0].units[0].state = UnitState::Ready;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].fame, 2);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());

    // End turn: Turn-duration modifiers expire and per-turn unit tracking clears.
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::UnitArmorBonus { .. }
            | ModifierEffect::BannerGloryFameTracking { .. }
            | ModifierEffect::UnitCombatBonus { .. }
    )));
}

#[test]
fn banner_of_glory_powered_credits_earlier_unit_attacks_and_blocks_retroactively() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_UTEM_CROSSBOWMEN, 2, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();

    // Step 1: unit_0 makes a Ranged Attack BEFORE powered Banner of Glory is played.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 2, // Ranged 2 Physical
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 2);
    assert_eq!(state.players[0].fame, 0);

    // Step 2: Ready unit_0 and Block in Block phase BEFORE powered Banner of Glory is played.
    state.players[0].units[0].state = UnitState::Ready;
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 1, // Block 3 Physical
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(
        state.players[0].units_attacked_or_blocked_this_turn,
        vec![UnitInstanceId::from(UNIT_INSTANCE_0)]
    );

    // Step 3: Play powered Banner of Glory in Attack phase -> retroactively grants +1 Fame (not +2!).
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);

    // Step 4: Ready unit_0 and attack again -> +1 Attack (3+1=4), NO duplicate Fame.
    state.players[0].units[0].state = UnitState::Ready;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0, // Attack 3 Physical
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].fame, 1);

    // Step 5: unit_1 attacks for the first time -> +1 Attack (2+1=3 -> total 7) and +1 Fame (1 -> 2).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_1),
            ability_index: 0, // Attack 2 Physical
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);
}

#[test]
fn banner_of_glory_basic_assigned_grants_armor_attack_block_and_repeatable_fame_only_to_attached_unit() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_GLORY]);
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();

    // Enter combat vs two Prowlers (Attack 4) and one Gargoyle (Attack 5).
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[
            mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
            mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1)),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();

    // Block phase: attached unit_0 gets +1 Block (3) and +1 Fame; unattached unit_1 gets base Block (2) and 0 Fame.
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 3);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_1),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 5); // 3 + 2 (unattached gets no bonus)
    assert_eq!(state.players[0].fame, 1);

    // AssignDamage:
    // - Prowlers (4 dmg) -> unit_0 (base 3 + 1 attached = 4): wounded, absorbs all 4 (0 leftover).
    // - Prowlers (4 dmg) -> unit_1 (base 3, unattached): wounded, absorbs 3 (1 leftover).
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let epoch = state.action_epoch;
    let res_u0 = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    assert!(res_u0.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 4, .. }
    )));

    let epoch = state.action_epoch;
    let res_u1 = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_1),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[1].wounded);
    assert!(
        !state.combat.as_ref().unwrap().enemies[1].attacks_damage_assigned[0],
        "Unattached unit_1 (armor 3) must leave 1 carryover from Prowlers (4 dmg)"
    );
    assert!(res_u1.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 3, .. }
    )));

    // Finish remaining 1 carryover damage from enemy 1 before moving to enemy 2.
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
    assert!(
        state.combat.as_ref().unwrap().enemies[1].attacks_damage_assigned[0],
        "Prowlers (enemy 1) attack 0 must be complete after assigning carryover to the hero"
    );

    // Heal unit_0 to test upper boundary: Gargoyle (5 dmg > 4 effective armor) leaves 1 carryover.
    state.players[0].units[0].wounded = false;
    let epoch = state.action_epoch;
    let res_garg = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 2,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(
        !state.combat.as_ref().unwrap().enemies[2].attacks_damage_assigned[0],
        "Gargoyle (5 dmg) vs effective armor 4 must leave 1 carryover"
    );
    assert!(res_garg.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 4, .. }
    )));

    // Heal & ready both units in Attack phase: attached unit_0 attacks again -> +1 Attack (3) and +1 Fame AGAIN (1 -> 2).
    state.players[0].units[0].wounded = false;
    state.players[0].units[0].state = UnitState::Ready;
    state.players[0].units[1].wounded = false;
    state.players[0].units[1].state = UnitState::Ready;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].fame, 2, "Attached Banner of Glory must grant +1 Fame every time the unit attacks or blocks");
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);

    // Unattached unit_1 attacks: base 2 (3 -> 5), Fame stays 2.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_1),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(state.players[0].fame, 2);
}

#[test]
fn banner_of_glory_covers_all_attack_and_block_unit_ability_variants() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_data::units::{UNIT_ALTEM_MAGES, UNIT_THUGS};
    use mk_types::ids::UnitInstanceId;

    let mut undo = UndoStack::new();

    // Helper: attach Banner of Glory to a single unit in combat, return (state, unit_iid).
    let setup_attached_combat = |unit_id: &str, level: u8, enemies: &[&str], phase: CombatPhase| {
        let mut state = setup_combat_game(enemies);
        let unit_iid = UnitInstanceId::from(UNIT_INSTANCE_0);
        state.players[0]
            .units
            .push(make_unit(UNIT_INSTANCE_0, unit_id, level, false));
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });
        state.players[0].fame = 0;
        state.combat.as_mut().unwrap().phase = phase;
        (state, unit_iid)
    };

    // 1. RangedAttack (Utem Crossbowmen ability 2: Ranged 2 -> 3)
    let (mut state, uid) =
        setup_attached_combat(UNIT_UTEM_CROSSBOWMEN, 2, &[ENEMY_PROWLERS], CombatPhase::RangedSiege);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(state.players[0].fame, 1);

    // 2. SiegeAttack (Catapults ability 0: Siege 3 -> 4)
    let (mut state, uid) =
        setup_attached_combat(UNIT_CATAPULTS, 3, &[ENEMY_DIGGERS], CombatPhase::RangedSiege);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 4);
    assert_eq!(state.players[0].fame, 1);

    // 3. AttackWithRepCost (Thugs ability 1: Attack 3 -> 4, Rep -1)
    let (mut state, uid) =
        setup_attached_combat(UNIT_THUGS, 1, &[ENEMY_PROWLERS], CombatPhase::Attack);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 1 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].fame, 1);

    // 4. AttackOrBlockWoundSelf — Attack path (Utem Swordsmen ability 2: Attack 6 -> 7)
    let (mut state, uid) =
        setup_attached_combat(UNIT_UTEM_SWORDSMEN, 2, &[ENEMY_PROWLERS], CombatPhase::Attack);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0, "Fame triggers when the choice resolves");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);
    assert_eq!(state.players[0].fame, 1);

    // 5. AttackOrBlockWoundSelf — Block path (Utem Swordsmen ability 2: Block 6 -> 7)
    let (mut state, uid) =
        setup_attached_combat(UNIT_UTEM_SWORDSMEN, 2, &[ENEMY_PROWLERS], CombatPhase::Block);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 7);
    assert_eq!(state.players[0].fame, 1);

    // 6. CoordinatedFire (Shocktroops ability 0: Ranged 1 -> 2 + Fame +1)
    let (mut state, uid) =
        setup_attached_combat(UNIT_SHOCKTROOPS, 2, &[ENEMY_PROWLERS], CombatPhase::RangedSiege);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 2);
    assert_eq!(state.players[0].fame, 1);

    // 7. AltemMagesColdFire — Attack path (ability 1, choice 0 = Free ColdFire Attack 5 -> 6)
    let (mut state, uid) =
        setup_attached_combat(UNIT_ALTEM_MAGES, 4, &[ENEMY_PROWLERS], CombatPhase::Attack);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 1 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(state.players[0].fame, 1);

    // 8. AltemMagesColdFire — Block path (ability 1, choice 1 = Free ColdFire Block 5 -> 6)
    let (mut state, uid) =
        setup_attached_combat(UNIT_ALTEM_MAGES, 4, &[ENEMY_PROWLERS], CombatPhase::Block);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 1 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 }, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 6);
    assert_eq!(state.players[0].fame, 1);

    // 9a. SelectCombatEnemy with bundled_ranged_attack > 0 — single enemy auto-resolve (Sorcerers ability 1: Ranged 3 -> 4)
    let (mut state, uid) =
        setup_attached_combat(UNIT_SORCERERS, 3, &[ENEMY_DIGGERS], CombatPhase::RangedSiege);
    push_mana_token(&mut state, 0, ManaColor::White);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 1 }, epoch).unwrap();
    let enemy_0_id = state.combat.as_ref().unwrap().enemies[0].instance_id.as_str().to_string();
    assert_eq!(state.combat.as_ref().unwrap().per_enemy_attack[&enemy_0_id].ranged, 4);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);

    // 9b. SelectCombatEnemy with bundled_ranged_attack > 0 — multi-enemy choice resolution (Sorcerers ability 2: Ranged 3 -> 4)
    let (mut state, uid) = setup_attached_combat(
        UNIT_SORCERERS,
        3,
        &[ENEMY_DIGGERS, ENEMY_PROWLERS],
        CombatPhase::RangedSiege,
    );
    push_mana_token(&mut state, 0, ManaColor::Green);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0, "Fame must wait for SelectCombatEnemy target choice");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 }, epoch).unwrap();
    let enemy_1_id = state.combat.as_ref().unwrap().enemies[1].instance_id.as_str().to_string();
    assert_eq!(state.combat.as_ref().unwrap().per_enemy_attack[&enemy_1_id].ranged, 4);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);
}

#[test]
fn banner_of_glory_does_not_trigger_on_non_attack_or_block_abilities() {
    use mk_data::cards::{CARD_BANNER_OF_FEAR, CARD_BANNER_OF_GLORY};
    use mk_data::units::UNIT_ALTEM_MAGES;
    use mk_types::ids::UnitInstanceId;

    let mut undo = UndoStack::new();

    // Helper: set up game with both powered AND attached Banner of Glory on unit_0.
    let setup_with_both_glories = |unit_id: &str, level: u8, in_combat: bool| {
        let mut state = if in_combat {
            setup_combat_game(&[ENEMY_PROWLERS])
        } else {
            setup_playing_game(vec![CARD_BANNER_OF_GLORY])
        };
        if in_combat {
            state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY)];
        }
        let unit_iid = UnitInstanceId::from(UNIT_INSTANCE_0);
        state.players[0]
            .units
            .push(make_unit(UNIT_INSTANCE_0, unit_id, level, false));
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });
        state.players[0].fame = 0;

        let mut u = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut u,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_BANNER_OF_GLORY),
                mana_color: None,
            },
            epoch,
        )
        .unwrap();
        (state, unit_iid)
    };

    // Move (Peasants ability 3) and Influence (Peasants ability 2)
    let (mut state, uid) = setup_with_both_glories(UNIT_PEASANTS, 1, false);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid.clone(), ability_index: 3 }, epoch).unwrap();
    state.players[0].units[0].state = UnitState::Ready;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // Heal / ReadyUnit / GainMana (Herbalist)
    let (mut state, uid) = setup_with_both_glories(UNIT_HERBALIST, 1, false);
    state.players[0].hand.push(CardId::from(mk_data::cards::CARD_WOUND));
    push_mana_token(&mut state, 0, ManaColor::Green);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid.clone(), ability_index: 0 }, epoch).unwrap();
    state.players[0].units[0].state = UnitState::Ready;
    let mut spent_peasants = make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false);
    spent_peasants.state = UnitState::Spent;
    state.players[0].units.push(spent_peasants);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid.clone(), ability_index: 1 }, epoch).unwrap();
    assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    state.players[0].units[0].state = UnitState::Ready;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // MoveOrInfluence (Magic Familiars ability 2)
    let (mut state, uid) = setup_with_both_glories(mk_data::units::UNIT_MAGIC_FAMILIARS, 2, false);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // GainCrystal (Illusionists ability 2, non-combat)
    let (mut state, uid) = setup_with_both_glories(UNIT_ILLUSIONISTS, 2, false);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].crystals.white, 1);
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // Pure debuff SelectCombatEnemy (Illusionists Cancel ability 1, in combat)
    let (mut state, uid) = setup_with_both_glories(UNIT_ILLUSIONISTS, 2, true);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    push_mana_token(&mut state, 0, ManaColor::White);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 1 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // Pure debuff SelectCombatEnemy (Shocktroops Weaken ability 1 & Taunt ability 2)
    let (mut state, uid) = setup_with_both_glories(UNIT_SHOCKTROOPS, 2, true);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid.clone(), ability_index: 1 }, epoch).unwrap();
    state.players[0].units[0].state = UnitState::Ready;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // GrantAllResistances (Altem Guardians ability 2, non-combat Turn duration)
    let (mut state, uid) = setup_with_both_glories(UNIT_ALTEM_GUARDIANS, 4, false);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // AltemMagesAttackModifier (ability 2: TransformAttacksToColdFire / AddSiegeToAllAttacks)
    let (mut state, uid) = setup_with_both_glories(UNIT_ALTEM_MAGES, 4, true);
    state.time_of_day = TimeOfDay::Night;
    push_mana_token(&mut state, 0, ManaColor::Black);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateUnit { unit_instance_id: uid, ability_index: 2 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());

    // UseBannerFear cancels an enemy attack (not a block) -> only Banner of Fear's +1 Fame, not Glory's.
    let (mut state, uid) = setup_with_both_glories(UNIT_PEASANTS, 1, true);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: uid.clone(),
        is_used_this_round: false,
    });
    let enemy_0_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: uid,
            enemy_instance_id: enemy_0_id,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].fame, 1, "Only Banner of Fear's +1 Fame should be awarded");
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());
}

#[test]
fn banner_of_glory_unit_armor_bonus_respects_boundary_stacking_and_scope() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::{ModifierId, UnitInstanceId};
    use mk_types::modifier::*;

    let mut undo = UndoStack::new();

    // 1. Poison boundary: Mummy (Attack 4 Physical Poison) vs Guardian Golems (base 3, Physical resist)
    // + Banner of Glory (+1 -> 4). Absorbed completely via resistance: no wound AND no poison.
    let mut state = setup_combat_game(&[ENEMY_MUMMY]);
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, mk_data::units::UNIT_GUARDIAN_GOLEMS, 2, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(!state.players[0].units[0].wounded);
    assert!(!state.players[0].units[0].poisoned);
    assert!(state.players[0].units[0].used_resistance_this_combat);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

    // 2. Stacking attached + powered Banner of Glory: Peasants (base 3) + 1 + 1 = 5.
    // Absorbs Gargoyle (5 dmg) completely (0 carryover); Medusa (6 dmg Paralyze) destroys it and leaves 1.
    let mut state = setup_combat_game(&[ENEMY_GARGOYLE, ENEMY_MEDUSA]);
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        is_used_this_round: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

    let epoch = state.action_epoch;
    let res_garg = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);
    assert!(
        state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "5 damage should be completely absorbed by effective armor 5"
    );
    assert!(res_garg.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 5, .. }
    )));

    // Heal Peasants before Medusa (6 Paralyze) to verify effective armor 5 absorbs 5 and leaves 1.
    state.players[0].units[0].wounded = false;
    let epoch = state.action_epoch;
    let res_medusa = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(
        state.players[0].units.is_empty(),
        "6 Paralyze damage must destroy Peasants"
    );
    assert!(
        !state.combat.as_ref().unwrap().enemies[1].attacks_damage_assigned[0],
        "Medusa (6 dmg) vs effective armor 5 must leave 1 carryover"
    );
    assert!(res_medusa.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::DamageAssigned { damage: 5, .. }
    )));

    // 3. OneUnit-scoped UnitArmorBonus protects only the targeted unit.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_ONE_UNIT_ARMOR),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::OneUnit { unit_index: 1 },
        effect: ModifierEffect::UnitArmorBonus { amount: 1 },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "Unit 0 (armor 3, outside OneUnit(1) scope) must leave 1 carryover from Prowlers (4 dmg)"
    );
    // Finish remaining 1 carryover damage from enemy 0 before moving to enemy 1.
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
    assert!(
        state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0],
        "Prowlers (enemy 0) attack 0 must be complete after assigning carryover to the hero"
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_1),
        },
        epoch,
    )
    .unwrap();
    assert!(
        state.combat.as_ref().unwrap().enemies[1].attacks_damage_assigned[0],
        "Unit 1 (armor 4, inside OneUnit(1) scope) must absorb all 4 damage with 0 carryover"
    );

    // 4. Multiplayer isolation: Player 0's powered Banner of Glory does NOT buff or grant Fame for Player 1.
    let mut mp_state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    mp_state.round_phase = RoundPhase::PlayerTurns;
    mp_state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY)];
    mp_state.players[1]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    mp_state.players[0].fame = 0;
    mp_state.players[1].fame = 0;
    let epoch = mp_state.action_epoch;
    apply_legal_action(
        &mut mp_state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    mp_state.current_player_index = 1;
    crate::combat::execute_enter_combat(
        &mut mp_state,
        1,
        &[mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    mp_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = mp_state.action_epoch;
    apply_legal_action(
        &mut mp_state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(mp_state.players[1].combat_accumulator.attack.normal, 2);
    assert_eq!(mp_state.players[1].fame, 0);
    assert_eq!(mp_state.players[0].fame, 0);

    // Player 1's unit also does NOT receive Player 0's UnitArmorBonus.
    mp_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let epoch = mp_state.action_epoch;
    apply_legal_action(
        &mut mp_state,
        &mut undo,
        1,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .unwrap();
    assert!(mp_state.players[1].units[0].wounded);
}

#[test]
fn banner_of_glory_basic_and_powered_stack_and_undo_restores_tracking() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::UnitInstanceId;
    use mk_types::modifier::ModifierEffect;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let unit_iid = UnitInstanceId::from(UNIT_INSTANCE_0);
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();

    // First attack: +2 attack (base 2 + 1 attached + 1 powered = 4), +2 Fame (+1 attached + 1 powered).
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_iid.clone(),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);

    // Undo restores Fame, combat.fame_gained, units_attacked_or_blocked_this_turn, and BannerGloryFameTracking.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 0);
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());
    let tracking_empty = state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            ModifierEffect::BannerGloryFameTracking {
                unit_instance_ids_awarded
            } if unit_instance_ids_awarded.is_empty()
        )
    });
    assert!(tracking_empty, "Undo must clear unit_instance_ids_awarded on BannerGloryFameTracking");

    // Re-apply attack -> +2 Fame; ready and attack a 2nd time -> +1 attached Fame only (total 3).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_iid.clone(),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].fame, 2);
    state.players[0].units[0].state = UnitState::Ready;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_iid,
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 3);
}

#[test]
fn banner_of_glory_powered_applies_to_call_to_arms_borrowed_unit() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::{UnitId, UnitInstanceId};

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY), CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    // Attach basic Banner of Glory to recruited unit_0 — borrowed unit must NOT receive attached bonus.
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        is_used_this_round: false,
    });
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    push_mana_token(&mut state, 0, ManaColor::White);
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();

    // Cast Call to Arms basic to borrow Peasants Attack 2 from the Unit Offer.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    // Borrowed Peasants gets +1 from powered Glory (2+1=3, NOT +2 from unit_0's attached Glory)
    // and +1 powered Fame (NOT +2).
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);
}

#[test]
fn banner_of_glory_retroactive_call_to_arms_non_combat_and_forfeit_expiry() {
    use mk_data::cards::CARD_BANNER_OF_GLORY;
    use mk_types::ids::{UnitId, UnitInstanceId};
    use mk_types::modifier::ModifierEffect;

    // 1. Call to Arms borrowed attack BEFORE powered Glory -> retroactive +1 Fame when Glory
    // is played, plus a distinct +1 Fame when recruited Peasants attacks afterward.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![
        CardId::from(CARD_CALL_TO_ARMS),
        CardId::from(CARD_BANNER_OF_GLORY),
    ];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    push_mana_token(&mut state, 0, ManaColor::White);
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(state.players[0].units_attacked_or_blocked_this_turn.len(), 1);

    // Play powered Banner of Glory -> retroactive +1 Fame for borrowed unit.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);

    // Activate recruited Peasants -> distinct ID earns second +1 Fame and +1 Attack.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5); // 2 + 3
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);

    // 2. Playing powered Glory OUTSIDE combat after combat 1 ended credits earlier unit retroactively
    // (state.combat == None), and ForfeitTurn retires all Turn-duration Glory modifiers + history.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_GLORY)];
    state.players[0].deck.clear();
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0].fame = 0;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    // End combat before playing powered Glory.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());

    // Play powered Glory outside combat -> retroactive +1 Fame to player.fame.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].fame, 1);

    // ForfeitTurn must expire Turn-duration Banner of Glory modifiers and clear turn history.
    state.end_of_round_announced_by = Some(mk_types::ids::PlayerId::from(
        crate::dummy_player::DUMMY_PLAYER_ID,
    ));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, epoch).unwrap();
    assert!(state.players[0].units_attacked_or_blocked_this_turn.is_empty());
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::UnitCombatBonus { .. }
            | ModifierEffect::UnitArmorBonus { .. }
            | ModifierEffect::BannerGloryFameTracking { .. }
    )));
}

// =========================================================================
// Assigned banner card ownership & lifecycle (#1376)
// =========================================================================

const MOD_TB_TEST: &str = "tb_test";
const MOD_ONE_UNIT_TEST: &str = "one_unit_test";

#[test]
fn assigned_banner_not_returned_to_hand_by_time_bending() {
    use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_SPACE_BENDING};
    use mk_types::ids::{ModifierId, UnitInstanceId};
    use mk_types::modifier::*;

    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);
    let mut state = setup_playing_game(vec![CARD_BANNER_OF_COURAGE, CARD_MARCH]);
    state.players[0].deck.clear();
    state.players[0].discard.clear();
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: unit_0.clone(),
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.players[0].play_area.is_empty(),
        "Assigned banner must not be placed in play_area"
    );

    // Play March and trigger Time Bending so play_area cards return to hand.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    let pid = state.players[0].id.clone();
    state.players[0]
        .play_area
        .push(CardId::from(CARD_SPACE_BENDING));
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TB_TEST),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SPACE_BENDING),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::TimeBendingActive,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(
        state.players[0]
            .hand
            .iter()
            .all(|c| c.as_str() != CARD_BANNER_OF_COURAGE),
        "Time Bending must not return an assigned banner to hand"
    );
    assert!(
        state.players[0]
            .discard
            .iter()
            .all(|c| c.as_str() != CARD_BANNER_OF_COURAGE),
        "Assigned banner must stay out of discard"
    );
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MARCH),
        "Time Bending should still return normal played cards to hand"
    );
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(state.players[0].attached_banners[0].unit_instance_id, unit_0);

    // Next turn must not offer re-assigning or powering the already-attached banner.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignBanner { card_id, .. }
                | LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_BANNER_OF_COURAGE
        )),
        "Attached banner must not be re-playable or re-assignable after Time Bending"
    );
}

#[test]
fn assigned_banner_not_shuffled_into_deck_on_round_reset() {
    use mk_data::cards::CARD_BANNER_OF_COURAGE;
    use mk_types::ids::UnitInstanceId;

    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);
    let mut state = setup_playing_game(vec![CARD_BANNER_OF_COURAGE, CARD_MARCH]);
    state.players[0].deck.clear();
    state.players[0].discard.clear();
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    // Trigger round end immediately after this final turn.
    state.end_of_round_announced_by = Some(state.players[0].id.clone());

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: unit_0.clone(),
        },
        epoch,
    )
    .unwrap();
    // Mark banner used this round so we also verify round reset refreshes it.
    state.players[0].attached_banners[0].is_used_this_round = true;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(state.round, 2, "Should have transitioned to round 2");
    let p = &state.players[0];
    assert!(
        p.hand
            .iter()
            .chain(p.deck.iter())
            .chain(p.discard.iter())
            .chain(p.play_area.iter())
            .all(|c| c.as_str() != CARD_BANNER_OF_COURAGE),
        "Assigned banner must not be shuffled into deed deck or drawn on round reset"
    );
    assert_eq!(p.attached_banners.len(), 1);
    assert_eq!(p.attached_banners[0].banner_id.as_str(), CARD_BANNER_OF_COURAGE);
    assert_eq!(p.attached_banners[0].unit_instance_id, unit_0);
    assert!(
        !p.attached_banners[0].is_used_this_round,
        "Round reset should flip attached banners face up"
    );
    assert_eq!(p.hand, vec![CardId::from(CARD_MARCH)]);
}

#[test]
fn assigning_another_banner_to_same_unit_discards_previous_banner() {
    use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FORTITUDE};
    use mk_types::ids::UnitInstanceId;

    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);
    let mut state = setup_playing_game(vec![CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FORTITUDE]);
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: unit_0.clone(),
        },
        epoch,
    )
    .unwrap();

    // Assign Banner of Fortitude to the same unit — Courage moves to discard (Rulebook 8a).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: unit_0.clone(),
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].hand.is_empty());
    assert!(state.players[0].play_area.is_empty());
    assert_eq!(
        state.players[0].discard,
        vec![CardId::from(CARD_BANNER_OF_COURAGE)]
    );
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_BANNER_OF_FORTITUDE
    );
    assert_eq!(state.players[0].attached_banners[0].unit_instance_id, unit_0);

    // Undo restores the previous banner attachment and hand/discard cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_BANNER_OF_FORTITUDE)]
    );
    assert!(state.players[0].discard.is_empty());
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_BANNER_OF_COURAGE
    );
}

#[test]
fn disband_unit_for_reward_detaches_banner_rejects_bonds_unit_and_reindexes_modifiers() {
    use mk_data::cards::CARD_BANNER_OF_COURAGE;
    use mk_types::ids::{ModifierId, UnitId, UnitInstanceId};
    use mk_types::modifier::*;
    use mk_types::pending::{ActivePending, SiteReward};

    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);
    let unit_1 = UnitInstanceId::from(UNIT_INSTANCE_1);
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].command_tokens = 2;
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(unit_1.clone());
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: unit_0.clone(),
        is_used_this_round: false,
    });
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_ONE_UNIT_TEST),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::OneUnit { unit_index: 1 },
        effect: ModifierEffect::UnitCombatBonus {
            attack_bonus: 1,
            block_bonus: 1,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST)];
    state.decks.unit_deck = vec![UnitId::from(UNIT_FORESTERS)];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    // Enumeration must offer ordinary unit_0 for disband, NOT Bonds of Loyalty unit_1.
    let mut undo = UndoStack::new();
    undo.save(&state);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let disband_targets: Vec<UnitInstanceId> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::DisbandUnitForReward { unit_instance_id, .. } => {
                Some(unit_instance_id.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        disband_targets,
        vec![unit_0.clone()],
        "Bonds of Loyalty unit must not be offered as a DisbandUnitForReward target"
    );

    // Direct DisbandUnitForReward targeting Bonds of Loyalty unit_1 must be rejected cleanly.
    let epoch = state.action_epoch;
    let bonds_err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DisbandUnitForReward {
            unit_instance_id: unit_1.clone(),
            reward_unit_id: UnitId::from(UNIT_HERBALIST),
        },
        epoch,
    );
    assert!(bonds_err.is_err());
    assert!(
        undo.can_undo(),
        "Rejected Bonds DisbandUnitForReward must not clear undo checkpoint"
    );
    assert_eq!(state.players[0].bonds_of_loyalty_unit_instance_id, Some(unit_1.clone()));
    assert!(state.players[0].pending.active.is_some());

    // Rejected DisbandUnitForReward (reward unit not in offer) must not mutate state or undo stack.
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DisbandUnitForReward {
            unit_instance_id: unit_0.clone(),
            reward_unit_id: UnitId::from(UNIT_FORESTERS),
        },
        epoch,
    );
    assert!(err.is_err());
    assert!(undo.can_undo(), "Rejected DisbandUnitForReward must not clear undo checkpoint");
    assert!(state.players[0].pending.active.is_some());
    assert_eq!(state.players[0].units.len(), 2);

    // Valid DisbandUnitForReward on ordinary unit_0 detaches banner to discard and reindexes OneUnit.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DisbandUnitForReward {
            unit_instance_id: unit_0,
            reward_unit_id: UnitId::from(UNIT_HERBALIST),
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].attached_banners.is_empty());
    assert_eq!(
        state.players[0].discard,
        vec![CardId::from(CARD_BANNER_OF_COURAGE)]
    );
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id,
        Some(unit_1.clone())
    );
    assert_eq!(state.players[0].units[0].instance_id, unit_1);
    assert!(matches!(
        state.active_modifiers[0].scope,
        ModifierScope::OneUnit { unit_index: 0 }
    ));
}

#[test]
fn unit_destroyed_with_mysterious_box_banner_does_not_duplicate_card() {
    use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_MYSTERIOUS_BOX};
    use mk_types::ids::UnitInstanceId;
    use mk_types::state::{MysteriousBoxState, MysteriousBoxUsage};

    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);
    let mut state = setup_combat_game(&[ENEMY_MEDUSA]);
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
    state.players[0].mysterious_box_state = Some(MysteriousBoxState {
        revealed_artifact_id: CardId::from(CARD_BANNER_OF_COURAGE),
        used_as: MysteriousBoxUsage::Banner,
        played_card_from_hand_before_play: true,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
        unit_instance_id: unit_0.clone(),
        is_used_this_round: false,
    });
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_0,
        },
        epoch,
    )
    .unwrap();

    // Temporary attachment removed without duplicating mysterious_box into discard early.
    assert!(state.players[0].units.is_empty());
    assert!(state.players[0].attached_banners.is_empty());
    assert!(state.players[0].discard.is_empty());
    assert_eq!(
        state.players[0].play_area,
        vec![CardId::from(CARD_MYSTERIOUS_BOX)]
    );

    // End combat and end turn: apply_mysterious_box_cleanup moves mysterious_box to discard once.
    state.combat = None;
    crate::end_turn::end_turn(&mut state, 0).unwrap();
    let box_in_discard = state.players[0]
        .discard
        .iter()
        .filter(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
        .count();
    assert_eq!(box_in_discard, 1, "Mysterious Box must appear in discard exactly once");
    assert!(state.players[0].play_area.is_empty());
}

#[test]
fn assigned_banner_counts_for_greatest_loot_without_double_counting_mysterious_box() {
    use mk_data::cards::{CARD_BANNER_OF_GLORY, CARD_MYSTERIOUS_BOX};
    use mk_types::ids::UnitInstanceId;
    use mk_types::scoring::{AchievementCategory, POINTS_PER_ARTIFACT};

    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);
    let mut state = setup_playing_game(vec![CARD_BANNER_OF_GLORY]);
    state.players[0].deck.clear();
    state.players[0].discard.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: unit_0,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(
        crate::scoring::calculate_category_base_points(
            AchievementCategory::GreatestLoot,
            &state.players[0],
            &state,
        ),
        POINTS_PER_ARTIFACT,
        "Assigned banner in attached_banners must still score Greatest Loot"
    );

    // Temporary Mysterious Box attached to a live unit while also in play_area scores once.
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));
    state.players[0].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
        unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_1),
        is_used_this_round: false,
    });
    assert_eq!(
        crate::scoring::calculate_category_base_points(
            AchievementCategory::GreatestLoot,
            &state.players[0],
            &state,
        ),
        2 * POINTS_PER_ARTIFACT,
        "Temporary Mysterious Box banner must not be double-counted"
    );
}

#[test]
fn assign_banner_supports_all_six_banners_and_validates_before_mutating_undo() {
    use mk_data::cards::{BANNER_CARD_IDS, CARD_BANNER_OF_COURAGE};
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(BANNER_CARD_IDS.to_vec());
    for i in 0..BANNER_CARD_IDS.len() {
        let iid = format!("unit_{}", i);
        state.players[0]
            .units
            .push(make_unit(&iid, UNIT_PEASANTS, 1, false));
        // Banner of Command can only be assigned to a unit recruited this turn.
        state.players[0]
            .units_recruited_this_turn
            .push(UnitInstanceId::from(iid));
    }

    let mut undo = UndoStack::new();
    for (i, &banner_id) in BANNER_CARD_IDS.iter().enumerate() {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignBanner {
                hand_index: 0,
                card_id: CardId::from(banner_id),
                unit_instance_id: UnitInstanceId::from(format!("unit_{}", i)),
            },
            epoch,
        )
        .unwrap();
    }
    assert_eq!(state.players[0].attached_banners.len(), BANNER_CARD_IDS.len());
    assert!(state.players[0].play_area.is_empty());

    // Invalid AssignBanner calls must fail without touching undo_stack or state.
    let mut reject_state = setup_playing_game(vec![CARD_MARCH, CARD_BANNER_OF_COURAGE]);
    reject_state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    let mut reject_undo = UndoStack::new();

    // Non-banner card rejected
    let epoch = reject_state.action_epoch;
    assert!(apply_legal_action(
        &mut reject_state,
        &mut reject_undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .is_err());
    assert!(!reject_undo.can_undo());

    // During combat rejected
    reject_state.combat = Some(Box::new(CombatState::default()));
    let epoch = reject_state.action_epoch;
    assert!(apply_legal_action(
        &mut reject_state,
        &mut reject_undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 1,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .is_err());
    assert!(!reject_undo.can_undo());

    // While resting rejected
    reject_state.combat = None;
    reject_state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let epoch = reject_state.action_epoch;
    assert!(apply_legal_action(
        &mut reject_state,
        &mut reject_undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 1,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .is_err());
    assert!(!reject_undo.can_undo());

    // Duplicate same banner on same unit rejected
    reject_state.players[0].flags.remove(PlayerFlags::IS_RESTING);
    reject_state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        is_used_this_round: false,
    });
    let epoch = reject_state.action_epoch;
    assert!(apply_legal_action(
        &mut reject_state,
        &mut reject_undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 1,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .is_err());
    assert!(!reject_undo.can_undo());
    assert_eq!(reject_state.players[0].hand.len(), 2);

    // Active pending choice rejected
    reject_state.players[0].attached_banners.clear();
    reject_state.players[0].pending.active =
        Some(mk_types::pending::ActivePending::BannerProtectionChoice);
    let epoch = reject_state.action_epoch;
    assert!(apply_legal_action(
        &mut reject_state,
        &mut reject_undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 1,
            card_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_0),
        },
        epoch,
    )
    .is_err());
    assert!(!reject_undo.can_undo());
    assert!(
        matches!(
            reject_state.players[0].pending.active,
            Some(mk_types::pending::ActivePending::BannerProtectionChoice)
        ),
        "Rejected AssignBanner must preserve active pending choice"
    );
}

#[test]
fn assign_banner_capacity_guard_matches_enumeration_and_allows_replacement() {
    use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FORTITUDE};
    use mk_types::ids::UnitInstanceId;
    use mk_types::state::MAX_BANNERS;

    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);
    let unit_1 = UnitInstanceId::from(UNIT_INSTANCE_1);
    let mut state = setup_playing_game(vec![CARD_BANNER_OF_FORTITUDE]);
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_1, UNIT_PEASANTS, 1, false));

    // Fill attached_banners to MAX_BANNERS on unit_0 while leaving unit_1 unbannered.
    for _ in 0..MAX_BANNERS {
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: unit_0.clone(),
            is_used_this_round: false,
        });
    }

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let assign_targets: Vec<UnitInstanceId> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::AssignBanner { unit_instance_id, .. } => Some(unit_instance_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        assign_targets,
        vec![unit_0.clone()],
        "At full capacity, only replacing an already-bannered unit should be enumerated"
    );

    // Direct apply to unbannered unit_1 must be rejected without panicking or saving undo.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: unit_1,
        },
        epoch,
    )
    .is_err());
    assert!(!undo.can_undo());

    // Direct apply replacing unit_0's banners succeeds cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: unit_0.clone(),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_BANNER_OF_FORTITUDE
    );
    assert_eq!(state.players[0].discard.len(), MAX_BANNERS);
}

#[test]
fn assign_banner_after_move_leaving_only_wounds_allows_end_turn() {
    use mk_types::hex::HexCoord;
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_GLORY, CARD_WOUND]);
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_FORESTERS, 1, false));
    let origin = HexCoord::new(0, 0);
    let empty_hex = HexCoord::new(1, 0);
    state.players[0].position = Some(origin);
    state.map.hexes.insert(
        empty_hex.key(),
        HexState {
            coord: empty_hex,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            enemies: arrayvec::ArrayVec::new(),
            rampaging_enemies: arrayvec::ArrayVec::new(),
            shield_tokens: Vec::new(),
            ruins_token: None,
        },
    );

    let mut undo = UndoStack::new();
    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);

    // Activate Foresters Move 2 -> Move to empty Plains hex -> AssignBanner leaving [CARD_WOUND].
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_0.clone(),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: empty_hex,
            cost: 2,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: unit_0,
        },
        epoch,
    )
    .unwrap();

    // Irreversible checkpoint removes Undo; EndTurn must still be enumerated and succeed.
    undo.set_checkpoint();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::EndTurn),
        "EndTurn must be offered after moving and assigning a Banner leaving only Wounds, got {:?}",
        legal.actions
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 1);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
}

#[test]
fn assign_banner_after_site_interaction_leaving_only_wounds_allows_end_turn() {
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_GLORY, CARD_WOUND]);
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_FORESTERS, 1, false));
    crate::action_pipeline::tests::test_sites::place_player_on_site(&mut state, SiteType::Village);

    let mut undo = UndoStack::new();
    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: unit_0,
        },
        epoch,
    )
    .unwrap();

    undo.set_checkpoint();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::EndTurn),
        "EndTurn must be offered after BeginInteraction + AssignBanner leaving only Wounds, got {:?}",
        legal.actions
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 1);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
}

#[test]
fn assign_banner_at_turn_start_offers_end_turn_and_declare_rest_and_undo_restores_flags() {
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_GLORY, CARD_WOUND]);
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0]
        .units
        .push(make_unit(UNIT_INSTANCE_0, UNIT_FORESTERS, 1, false));
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Blue,
        free_rotate_available: true,
    });

    let mut undo = UndoStack::new();
    let unit_0 = UnitInstanceId::from(UNIT_INSTANCE_0);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: unit_0,
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 1);
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(
        !state.players[0]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available,
        "AssignBanner leaves turn start and clears Master of Chaos free rotate"
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::EndTurn),
        "EndTurn must be offered after turn-start AssignBanner"
    );
    assert!(
        legal.actions.contains(&LegalAction::DeclareRest),
        "DeclareRest must remain offered before move/action after turn-start AssignBanner"
    );

    // Undo restores card-play tracking and turn-start state cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 0);
    assert!(
        state.players[0]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available,
        "Undo must restore Master of Chaos free rotate availability"
    );
}

#[test]
fn banner_of_protection_powered_playable_in_all_combat_phases_and_end_turn_flow() {
    let banner_powered = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_BANNER_OF_PROTECTION),
        mana_color: None,
    };

    // Non-combat playability.
    let non_combat = setup_playing_game(vec![CARD_BANNER_OF_PROTECTION]);
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&non_combat, 0, &undo);
    assert!(
        legal.actions.contains(&banner_powered),
        "Banner of Protection powered must be playable outside combat"
    );

    // Enumerated in RangedSiege, Block, and Attack.
    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
    ] {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_PROTECTION)];
        state.combat.as_mut().unwrap().phase = phase;
        let undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.contains(&banner_powered),
            "Banner of Protection powered must be enumerated in combat phase {phase:?}"
        );
    }

    // AssignDamage intentionally enumerates no card actions (pinned invariant).
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_PROTECTION)];
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        let undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.contains(&banner_powered),
            "AssignDamage preserves the no-card-play invariant"
        );
    }

    // End-to-end: play powered during RangedSiege -> immediately moved to removed_cards,
    // take a wound in AssignDamage, EndTurn offers BannerProtectionChoice, and declining
    // keeps wounds AND leaves the banner in removed_cards.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_PROTECTION)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0].armor = 2;
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &banner_powered, epoch).unwrap();
    assert!(
        state.players[0]
            .removed_cards
            .iter()
            .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION),
        "Banner of Protection must move immediately to removed_cards when played powered"
    );
    assert!(
        state.players[0].play_area.is_empty(),
        "Banner of Protection must not remain in play_area after powered play"
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE));

    // Advance RangedSiege -> Block -> AssignDamage (auto-assigned to Hero) -> Attack -> end combat.
    for _ in 0..4 {
        if state.combat.is_none() {
            break;
        }
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert!(state.combat.is_none());
    let wounds_before = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_before, 2, "Prowlers 4 Physical vs Hero Armor 2 must deal 2 wounds");

    // EndTurn offers BannerProtectionChoice.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::BannerProtectionChoice)
    ));

    // Declining keeps wounds AND leaves Banner of Protection in removed_cards.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveBannerProtection { remove_all: false },
        epoch,
    )
    .unwrap();
    let wounds_after = state.players[0]
        .hand
        .iter()
        .chain(state.players[0].discard.iter())
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_after, wounds_before, "Declining must keep wounds");
    assert!(
        state.players[0]
            .removed_cards
            .iter()
            .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION),
        "Banner of Protection must stay in removed_cards after declining wound removal"
    );
}

#[test]
fn banner_of_command_basic_recruits_at_limit_and_rejects_preexisting_unit() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_types::ids::{UnitId, UnitInstanceId};

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_COMMAND]);
    state.players[0].level = 1; // 1 normal command slot
    state.players[0]
        .units
        .push(make_unit("unit_existing", UNIT_PEASANTS, 1, false));
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];

    // Pre-existing unit cannot receive Banner of Command via AssignBanner.
    let mut undo = UndoStack::new();
    let legal_before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_before.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignBanner { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_COMMAND
        )),
        "AssignBanner(CARD_BANNER_OF_COMMAND) must not be enumerated for pre-existing units"
    );

    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignBanner {
                hand_index: 0,
                card_id: CardId::from(CARD_BANNER_OF_COMMAND),
                unit_instance_id: UnitInstanceId::from("unit_existing"),
            },
            epoch,
        )
        .is_err(),
        "Direct AssignBanner(CARD_BANNER_OF_COMMAND) on pre-existing unit must be rejected"
    );
}

fn setup_village_recruit_game(hand: Vec<&str>, offer_units: Vec<&str>) -> GameState {
    use mk_types::hex::HexCoord;
    use mk_types::ids::UnitId;
    use mk_types::state::Site;

    let mut state = setup_playing_game(hand);
    let pos = HexCoord::new(0, 0);
    state.players[0].position = Some(pos);
    state.map.hexes.entry(pos.key()).and_modify(|h| {
        h.site = Some(Site {
            site_type: SiteType::Village,
            owner: None,
            is_conquered: false,
            is_burned: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
            is_secret: false,
        });
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = offer_units.into_iter().map(UnitId::from).collect();
    state
}

#[test]
fn banner_of_command_basic_first_then_recruit_at_limit_auto_attaches() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;

    let mut state = setup_village_recruit_game(vec![CARD_BANNER_OF_COMMAND], vec![UNIT_PEASANTS]);
    state.players[0].level = 1; // 1 normal command slot
    state.players[0]
        .units
        .push(make_unit("unit_existing", UNIT_PEASANTS, 1, false));
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 1);

    let mut undo = UndoStack::new();
    // Play Basic for Influence 4 -> card goes to play_area; no prompt because no unit recruited yet.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0]
        .play_area
        .iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND));

    // Recruit Peasants (cost 4) using the temporary slot from play_area Banner of Command.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let recruit_action = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit { unit_id, use_bonds_of_loyalty: false, .. }
                    if unit_id.as_str() == UNIT_PEASANTS
            )
        })
        .cloned()
        .expect("RecruitUnit must be enumerated when Banner of Command Basic is in play_area");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_action, epoch).unwrap();

    assert_eq!(state.players[0].units.len(), 2);
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 2);
    let new_unit_id = state.players[0].units[1].instance_id.clone();
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_BANNER_OF_COMMAND
    );
    assert_eq!(
        state.players[0].attached_banners[0].unit_instance_id,
        new_unit_id
    );
    assert!(
        !state.players[0]
            .play_area
            .iter()
            .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND),
        "Attached Banner of Command must leave play_area"
    );
    assert!(
        !state.players[0]
            .discard
            .iter()
            .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND),
        "Attached Banner of Command must not enter discard"
    );
    assert!(state.players[0]
        .units_recruited_this_turn
        .contains(&new_unit_id));
}

#[test]
fn banner_of_command_recruit_first_then_basic_and_hand_assign_and_end_turn_clear() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_types::pending::ChoiceResolution;

    // 1. Recruit first, then play Banner of Command Basic -> offers BannerOfCommandAssign [new, Skip].
    let mut state = setup_village_recruit_game(vec![CARD_BANNER_OF_COMMAND], vec![UNIT_PEASANTS]);
    state.players[0].level = 1;
    state.players[0].influence_points = 4;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    let new_unit_id = state.players[0].units[0].instance_id.clone();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);
    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 2);
            assert!(matches!(
                &choice.resolution,
                ChoiceResolution::BannerOfCommandAssign { eligible_unit_instance_ids }
                    if eligible_unit_instance_ids == &vec![new_unit_id.clone()]
            ));
        }
        other => panic!("Expected BannerOfCommandAssign choice, got {:?}", other),
    }

    // Choose option 0 to attach from play_area.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].unit_instance_id,
        new_unit_id
    );
    assert!(state.players[0].play_area.is_empty());
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 2);

    // End-of-turn reset clears units_recruited_this_turn.
    crate::end_turn::reset_player_turn(&mut state, 0);
    assert!(state.players[0].units_recruited_this_turn.is_empty());

    // 2. Recruit first, then AssignBanner directly from hand (forgoing Influence 4).
    let mut state2 = setup_village_recruit_game(vec![CARD_BANNER_OF_COMMAND], vec![UNIT_PEASANTS]);
    state2.players[0].level = 1;
    state2.players[0].influence_points = 4;
    let mut undo2 = UndoStack::new();
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    let new_unit_2 = state2.players[0].units[0].instance_id.clone();

    let legal = enumerate_legal_actions_with_undo(&state2, 0, &undo2);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignBanner { card_id, unit_instance_id, .. }
            if card_id.as_str() == CARD_BANNER_OF_COMMAND && *unit_instance_id == new_unit_2
    )));
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
            unit_instance_id: new_unit_2.clone(),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state2.players[0].attached_banners.len(), 1);
    assert_eq!(
        state2.players[0].attached_banners[0].unit_instance_id,
        new_unit_2
    );
    assert_eq!(crate::commerce::player_command_slots(&state2.players[0]), 2);
}

#[test]
fn banner_of_command_open_slot_skip_then_second_recruit_auto_binds() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_types::pending::ChoiceResolution;

    let mut state = setup_village_recruit_game(
        vec![CARD_BANNER_OF_COMMAND],
        vec![UNIT_PEASANTS, UNIT_PEASANTS],
    );
    state.players[0].level = 1; // 1 normal slot, 0 units
    state.players[0].influence_points = 4; // +4 from Basic = 8 total (2x Peasants)

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());

    // First recruit fits in the normal slot -> offers optional assignment.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[0].pending.active.as_ref(),
        Some(ActivePending::Choice(c))
            if matches!(c.resolution, ChoiceResolution::BannerOfCommandAssign { .. })
    ));

    // Skip attaching to unit 0 (choice_index = 1).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].attached_banners.is_empty());
    assert!(state.players[0]
        .play_area
        .iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND));

    // Second recruit uses the play_area Banner of Command slot and auto-binds to unit 1.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units.len(), 2);
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].unit_instance_id,
        state.players[0].units[1].instance_id
    );
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 2);
}

#[test]
fn banner_of_command_bonds_of_loyalty_slot_invariant_and_replacement_rebinding() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY;
    use mk_types::ids::{SkillId, UnitInstanceId};

    let mut state = setup_village_recruit_game(
        vec![CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_GLORY],
        vec![UNIT_PEASANTS],
    );
    state.players[0].level = 1; // 1 normal slot
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY)); // +1 Bonds slot
    state.players[0]
        .units
        .push(make_unit("u_normal", UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit("u_boc", UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COMMAND),
        unit_instance_id: UnitInstanceId::from("u_boc"),
        is_used_this_round: false,
    });

    // Level 1 (1) + Banner of Command (1) + Bonds of Loyalty (1) = 3 slots; 2 normal units used.
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 3);
    let slots = crate::commerce::recruit_slot_availability(&state.players[0]);
    assert!(!slots.has_normal_slot);
    assert!(slots.has_bonds_slot);
    assert_eq!(
        slots.has_normal_slot || slots.has_bonds_slot,
        state.players[0].units.len() < crate::commerce::player_command_slots(&state.players[0])
    );

    // maybe_bind_overflow_to_bonds_slot must NOT bind the 2nd unit covered by Banner of Command.
    crate::commerce::maybe_bind_overflow_to_bonds_slot(
        &mut state.players[0],
        UnitInstanceId::from("u_boc"),
    );
    assert!(state.players[0].bonds_of_loyalty_unit_instance_id.is_none());

    // Replacing Banner of Command with Banner of Glory while Bonds slot is open succeeds AND binds u_boc to Bonds.
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignBanner {
            hand_index: 1,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: UnitInstanceId::from("u_boc"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id,
        Some(UnitInstanceId::from("u_boc"))
    );
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 2);
    assert!(state.players[0]
        .discard
        .iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND));

    // Also verify recruiting with play_area Banner of Command when Bonds is unoccupied preserves Bonds slot.
    let mut state2 = setup_village_recruit_game(vec![CARD_BANNER_OF_COMMAND], vec![UNIT_PEASANTS]);
    state2.players[0].level = 1;
    state2.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    state2.players[0]
        .units
        .push(make_unit("u_normal", UNIT_PEASANTS, 1, false));
    let mut undo2 = UndoStack::new();
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
        },
        epoch,
    )
    .unwrap();
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(crate::commerce::player_command_slots(&state2.players[0]), 3);
    assert!(state2.players[0].bonds_of_loyalty_unit_instance_id.is_none());
    assert!(crate::commerce::recruit_slot_availability(&state2.players[0]).has_bonds_slot);
}

#[test]
fn replacing_banner_of_command_at_command_limit_rejected_and_combat_destroy_detaches() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_GLORY]);
    state.players[0].level = 1; // 1 normal slot
    state.players[0]
        .units
        .push(make_unit("u_normal", UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit("u_boc", UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COMMAND),
        unit_instance_id: UnitInstanceId::from("u_boc"),
        is_used_this_round: false,
    });
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 2);

    // Assigning Banner of Glory onto u_boc would drop command slots to 1 while holding 2 units -> rejected.
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignBanner { unit_instance_id, .. }
                if unit_instance_id.as_str() == "u_boc"
        )),
        "Must not enumerate replacing Banner of Command at Command limit"
    );
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignBanner { unit_instance_id, .. }
                if unit_instance_id.as_str() == "u_normal"
        )),
        "Replacing nothing on u_normal must remain legal"
    );
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignBanner {
                hand_index: 0,
                card_id: CardId::from(CARD_BANNER_OF_GLORY),
                unit_instance_id: UnitInstanceId::from("u_boc"),
            },
            epoch,
        )
        .is_err(),
        "Direct replacement of Banner of Command at Command limit must be rejected"
    );

    // Destroying u_boc via remove_player_unit detaches Banner of Command to discard and drops slots to 1.
    crate::action_pipeline::remove_player_unit(&mut state, 0, 1);
    assert_eq!(state.players[0].units.len(), 1);
    assert!(state.players[0].attached_banners.is_empty());
    assert!(state.players[0]
        .discard
        .iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND));
    assert_eq!(crate::commerce::player_command_slots(&state.players[0]), 1);
}

#[test]
fn banner_of_command_client_state_mirrors_unit_spent_ready() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_types::ids::UnitInstanceId;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0]
        .units
        .push(make_unit("u_boc", UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COMMAND),
        unit_instance_id: UnitInstanceId::from("u_boc"),
        is_used_this_round: false,
    });

    let pid = state.players[0].id.clone();
    let ready_view = crate::client_state::to_client_state(&state, &pid);
    assert!(!ready_view.players[0].attached_banners[0].is_used_this_round);

    state.players[0].units[0].state = UnitState::Spent;
    let spent_view = crate::client_state::to_client_state(&state, &pid);
    assert!(spent_view.players[0].attached_banners[0].is_used_this_round);
    assert!(
        !state.players[0].attached_banners[0].is_used_this_round,
        "Raw GameState flag must stay false so round-reset semantics remain independent"
    );

    state.players[0].units[0].state = UnitState::Ready;
    let readied_view = crate::client_state::to_client_state(&state, &pid);
    assert!(!readied_view.players[0].attached_banners[0].is_used_this_round);
}

#[test]
fn banner_of_command_powered_disbands_at_limit_awards_fame_and_respects_guards() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY;
    use mk_data::units::UNIT_DELPHANA_MASTERS;
    use mk_types::ids::{SkillId, UnitId, UnitInstanceId};
    use mk_types::pending::ChoiceResolution;

    let mut state = setup_playing_game(vec![CARD_BANNER_OF_COMMAND]);
    state.players[0].level = 1; // 1 normal slot
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY)); // +1 Bonds slot
    state.players[0]
        .units
        .push(make_unit("u_bonds", UNIT_PEASANTS, 1, false));
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(UnitInstanceId::from("u_bonds"));
    state.players[0]
        .units
        .push(make_unit("u_normal", UNIT_FORESTERS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: UnitInstanceId::from("u_normal"),
        is_used_this_round: false,
    });
    state.offers.units = vec![
        UnitId::from(mk_data::units::UNIT_MAGIC_FAMILIARS),
        UnitId::from(UNIT_DELPHANA_MASTERS),
        UnitId::from(UNIT_HERBALIST),
    ];

    let fame_before = state.players[0].fame;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();

    // Fame +2 already awarded before disband choice.
    assert_eq!(state.players[0].fame, fame_before + 2);
    // Explicit disband prompt opened even though only u_normal (index 1) is eligible (u_bonds excluded).
    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(c)) => {
            assert!(matches!(
                &c.resolution,
                ChoiceResolution::FreeRecruitDisband { eligible_unit_indices }
                    if eligible_unit_indices == &vec![1]
            ));
        }
        other => panic!("Expected FreeRecruitDisband choice, got {:?}", other),
    }

    // Disbanding u_normal detaches Banner of Courage to discard and auto-recruits Herbalist
    // (Magic Familiars and Delphana Masters remain excluded).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].units.len(), 2);
    assert_eq!(state.players[0].units[0].instance_id.as_str(), "u_bonds");
    assert_eq!(state.players[0].units[1].unit_id.as_str(), UNIT_HERBALIST);
    assert!(state.players[0].attached_banners.is_empty());
    assert!(state.players[0]
        .discard
        .iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COURAGE));
    assert!(state.players[0]
        .units_recruited_this_turn
        .contains(&state.players[0].units[1].instance_id));
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN),
        "FreeRecruit must not set HAS_RECRUITED_UNIT_THIS_TURN"
    );
    assert_eq!(state.offers.units.len(), 2, "Offer must not replenish mid-round");
}

#[test]
fn free_recruit_excludes_banner_of_command_unit_from_disband_and_preserves_continuation() {
    use mk_data::cards::CARD_BANNER_OF_COMMAND;
    use mk_types::effect::CardEffect;
    use mk_types::ids::{UnitId, UnitInstanceId};
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };
    use mk_types::pending::{ChoiceResolution, ContinuationEntry};

    let mut state = setup_playing_game(vec![CARD_CALL_TO_ARMS]);
    state.players[0].level = 1; // 1 normal slot
    state.players[0]
        .units
        .push(make_unit("u_boc", UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit("u_normal", UNIT_FORESTERS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COMMAND),
        unit_instance_id: UnitInstanceId::from("u_boc"),
        is_used_this_round: false,
    });
    // OneUnit modifier on u_normal (index 1) and u_boc (index 0) to confirm reindexing.
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("mod_on_normal"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::OneUnit { unit_index: 1 },
        effect: ModifierEffect::UnitCombatBonus {
            attack_bonus: 1,
            block_bonus: 0,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST), UnitId::from(UNIT_SHOCKTROOPS)];

    let mut queue = crate::effect_queue::EffectQueue::new();
    queue.push(CardEffect::FreeRecruit, Some(CardId::from(CARD_CALL_TO_ARMS)));
    queue.push(CardEffect::GainFame { amount: 3 }, Some(CardId::from(CARD_CALL_TO_ARMS)));
    match queue.drain(&mut state, 0) {
        crate::effect_queue::DrainResult::NeedsChoice {
            options,
            resolution,
            continuation,
        } => {
            assert_eq!(options.len(), 1);
            assert!(matches!(
                &resolution,
                ChoiceResolution::FreeRecruitDisband { eligible_unit_indices }
                    if eligible_unit_indices == &vec![1]
            ));
            state.players[0].pending.active = Some(ActivePending::Choice(
                mk_types::pending::PendingChoice {
                    card_id: Some(CardId::from(CARD_CALL_TO_ARMS)),
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: continuation
                        .into_iter()
                        .map(|entry| ContinuationEntry {
                            effect: entry.effect,
                            source_card_id: entry.source_card_id,
                        })
                        .collect(),
                    movement_bonus_applied: false,
                    resolution,
                },
            ));
        }
        other => panic!("Expected FreeRecruitDisband, got {:?}", other),
    }

    // Disbanding u_normal (index 1) transitions to FreeRecruitTarget [0, 1] preserving continuation.
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(c)) => {
            assert!(matches!(
                &c.resolution,
                ChoiceResolution::FreeRecruitTarget { eligible_unit_indices }
                    if eligible_unit_indices == &vec![0, 1]
            ));
            assert!(matches!(
                c.continuation.as_slice(),
                [ContinuationEntry { effect: CardEffect::GainFame { amount: 3 }, .. }]
            ));
        }
        other => panic!("Expected FreeRecruitTarget, got {:?}", other),
    }
    assert!(
        state.active_modifiers.is_empty(),
        "OneUnit modifier on disbanded unit must be removed by remove_player_unit"
    );

    let fame_before = state.players[0].fame;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 }, // Shocktroops
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units[1].unit_id.as_str(), UNIT_SHOCKTROOPS);
    assert_eq!(state.players[0].fame, fame_before + 3);
}
