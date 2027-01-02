//! Integration tests for PvP Damage Assignment (`#456`), Artifact Stealing & Forced
//! Retreat (`#457`), and Combat Outcome & Fame (`#458`).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_GLORY, CARD_FROST_BRIDGE,
    CARD_INTO_THE_HEAT, CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_RAGE, CARD_RUBY_RING, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    blitz_conquest_2p, full_conquest_2p, SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_FULL_CONQUEST_2P,
};
use mk_data::skills::SKILL_KRANG_BATTLE_FRENZY;
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_FIRE_MAGES, UNIT_GUARDIAN_GOLEMS, UNIT_PEASANTS, UNIT_SCOUTS,
};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::combat_resolution::{pvp_attack_resisted_by_unit, pvp_unit_wound_damage_cost};
use mk_engine::end_turn::end_turn;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::pvp::{
    calculate_pvp_fame, validate_retreat_destination, PVP_ARTIFACT_STEAL_COST,
};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, EnemyColor, Hero, ManaColor, PvpArtifactLocation, PvpCombatOutcome,
    PvpCombatPhase, PvpDefenderAttendance, PvpSubPhase, RampagingEnemyType, ResistanceElement,
    RoundPhase, SiteType, Terrain, TileId, TimeOfDay, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::{HexCoord, HexEdge};
use mk_types::ids::{
    CardId, EnemyId, EnemyTokenId, ModifierId, PlayerId, SkillId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
    TerrainOrAll,
};
use mk_types::state::{
    BannerAttachment, ElementalValues, GameState, HexEnemy, HexState, MysteriousBoxState,
    MysteriousBoxUsage, PlayerFlags, PlayerUnit, PursuingEnemy, PvpPendingAttack, Site,
    VolkareMovementMode, VolkareState,
};

fn make_hex(coord: HexCoord, terrain: Terrain, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id: TileId::StartingA,
        site,
        enemies: ArrayVec::new(),
        rampaging_enemies: ArrayVec::new(),
        shield_tokens: Vec::new(),
        ruins_token: None,
    }
}

fn make_site(site_type: SiteType, is_conquered: bool, owner: Option<PlayerId>) -> Site {
    Site {
        site_type,
        owner,
        is_conquered,
        is_burned: false,
        city_color: (site_type == SiteType::City).then_some(BasicManaColor::Red),
        mine_color: None,
        is_secret: false,
        deep_mine_colors: None,
    }
}

fn give_unit(
    state: &mut GameState,
    player_idx: usize,
    instance_id: &str,
    unit_id: &str,
    level: u8,
    unit_state: UnitState,
    wounded: bool,
) {
    state.players[player_idx].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: unit_state,
        wounded,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
        poisoned: false,
    });
}

fn setup_pvp_3p_or_2p(
    seed: u32,
    heroes: &[Hero],
    attendance: PvpDefenderAttendance,
    combat_site: Option<Site>,
) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        seed,
        heroes,
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == "player_0")
        .unwrap() as u32;
    for p in &mut state.players {
        p.pending = Default::default();
        p.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        p.deck = vec![CardId::from(CARD_MARCH)];
    }

    let origin = HexCoord::new(0, 0);
    let combat_hex = HexCoord::new(1, 0);
    state
        .map
        .hexes
        .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
    state
        .map
        .hexes
        .insert(combat_hex.key(), make_hex(combat_hex, Terrain::Plains, combat_site));

    state.players[0].position = Some(origin);
    state.players[0].last_move_from = Some(origin);
    state.players[0].position = Some(combat_hex);
    state.players[0].turn_move_history = vec![origin, combat_hex];
    state.players[1].position = Some(combat_hex);
    if heroes.len() > 2 {
        state.players[2].position = Some(HexCoord::new(-2, 0));
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: PlayerId::from("player_1"),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance { attendance },
        epoch,
    )
    .unwrap();
    (state, undo)
}

fn enter_assign_damage(
    state: &mut GameState,
    phase: PvpCombatPhase,
    attacker_idx: usize,
    elements: ElementalValues,
) {
    let total = elements.total();
    let attacker_id = state.players[attacker_idx].id.clone();
    let pvp = state.pvp_combat.as_deref_mut().expect("active pvp");
    pvp.phase = phase;
    pvp.sub_phase = PvpSubPhase::AssignDamage;
    pvp.current_attacker_id = Some(attacker_id);
    pvp.consecutive_passes = 0;
    pvp.pending_attack = Some(PvpPendingAttack {
        elements,
        total_attack: total,
        remaining_damage: total,
        block_applied: 0,
        is_melee: phase == PvpCombatPhase::Melee,
        attacking_unit_ids: Vec::new(),
        contributions: Vec::new(),
        hero_contributed: false,
        taunt_redirect_unit_id: None,
        mana_spent: 0,
    });
}

#[test]
fn armor_thresholds_partial_rejection_unassignable_damage_and_undo_policies() {
    let (mut state, mut undo) =
        setup_pvp_3p_or_2p(1, &[Hero::Arythea, Hero::Tovak], PvpDefenderAttendance::Full, None);
    state.players[1].armor = 3;
    give_unit(&mut state, 1, "u_peasants", UNIT_PEASANTS, 1, UnitState::Ready, false);

    // Partial damage (2 < Hero armor 3 and Unit armor 3): only EndCombatPhase is legal.
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::RangedSiege,
        0,
        ElementalValues {
            fire: 2,
            ..Default::default()
        },
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::AssignPvpDamageToHero));
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::AssignPvpDamageToUnit { .. })));
    assert!(legal.actions.contains(&LegalAction::EndCombatPhase));

    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AssignPvpDamageToHero, epoch).is_err());
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from("u_peasants"),
        },
        epoch
    )
    .is_err());

    // Ending AssignDamage leaves 2 unassigned, swaps attacker to defender, and checkpoints undo.
    // Non-attacker (player_1) must see zero actions and be rejected on direct apply.
    assert!(enumerate_legal_actions_with_undo(&state, 1, &undo).actions.is_empty());
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 1, &LegalAction::AssignPvpDamageToHero, epoch).is_err());

    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.sub_phase, PvpSubPhase::Attack);
    assert_eq!(pvp.current_attacker_id.as_ref().map(|p| p.as_str()), Some("player_1"));

    // Aggressor AssignDamage with 8 damage is reversible via Undo before EndCombatPhase.
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 8,
            ..Default::default()
        },
    );
    let epoch = state.action_epoch;
    let res = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignPvpDamageToHero,
        epoch,
    )
    .unwrap();
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpDamageAssigned {
            damage: 3,
            target_unit_id: None,
            wounds: 1,
            fortitude_negated: false,
            knocked_out: false,
            ..
        }
    )));
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().remaining_damage, 5);
    assert!(undo.can_undo());

    // Undo restores remaining_damage to 8 and removes the Wound.
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().remaining_damage, 8);
    assert_eq!(state.players[1].wounds_received_this_turn.hand, 0);

    // Cross-player defender AssignDamage checkpoints undo immediately.
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        1,
        ElementalValues {
            physical: 4,
            ..Default::default()
        },
    );
    state.players[0].armor = 2;
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &LegalAction::AssignPvpDamageToHero, epoch).unwrap();
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
}

#[test]
fn unit_resistance_doubling_matrix_coldfire_and_armor_bonus_before_double() {
    // Pure math matrix
    let fire_only = ElementalValues {
        fire: 3,
        ..Default::default()
    };
    let cf_only = ElementalValues {
        cold_fire: 4,
        ..Default::default()
    };
    let mixed_fire_phys = ElementalValues {
        fire: 1,
        physical: 2,
        ..Default::default()
    };
    assert!(pvp_attack_resisted_by_unit(&fire_only, &[ResistanceElement::Fire]));
    assert!(!pvp_attack_resisted_by_unit(&cf_only, &[ResistanceElement::Fire]));
    assert!(pvp_attack_resisted_by_unit(&cf_only, &[ResistanceElement::Fire, ResistanceElement::Ice]));
    assert!(pvp_attack_resisted_by_unit(&mixed_fire_phys, &[ResistanceElement::Fire]));
    assert_eq!(pvp_unit_wound_damage_cost(4, &fire_only, &[ResistanceElement::Fire]), 8);
    assert_eq!(pvp_unit_wound_damage_cost(4, &cf_only, &[ResistanceElement::Fire]), 4);
    assert_eq!(pvp_unit_wound_damage_cost(3, &mixed_fire_phys, &[ResistanceElement::Fire]), 6);

    let (mut state, mut undo) =
        setup_pvp_3p_or_2p(2, &[Hero::Arythea, Hero::Tovak], PvpDefenderAttendance::Full, None);
    give_unit(&mut state, 1, "u_fm", UNIT_FIRE_MAGES, 3, UnitState::Ready, false); // Armor 4, Fire resist
    give_unit(&mut state, 1, "u_am", UNIT_ALTEM_MAGES, 4, UnitState::Ready, false); // Armor 5, Fire+Ice resist
    give_unit(&mut state, 1, "u_gg", UNIT_GUARDIAN_GOLEMS, 2, UnitState::Ready, false); // Armor 3, Phys resist

    // Banner of Glory (+1 Armor) on Guardian Golems -> effective 4, doubled vs Physical = 8.
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: UnitInstanceId::from("u_gg"),
        is_used_this_round: false,
    });

    // Mixed Fire 1 + Physical 2 (total 3): Fire Mages needs 8 (blocked), Guardian Golems needs 8 (blocked).
    enter_assign_damage(&mut state, PvpCombatPhase::RangedSiege, 0, mixed_fire_phys);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::AssignPvpDamageToUnit {
        unit_instance_id: UnitInstanceId::from("u_fm"),
    }));
    assert!(!legal.actions.contains(&LegalAction::AssignPvpDamageToUnit {
        unit_instance_id: UnitInstanceId::from("u_gg"),
    }));

    // ColdFire 4: Fire Mages (Armor 4, no Ice resist) needs 4 (allowed!), Altem Mages needs 10 (blocked).
    enter_assign_damage(&mut state, PvpCombatPhase::RangedSiege, 0, cf_only);
    let legal_cf = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_cf.actions.contains(&LegalAction::AssignPvpDamageToUnit {
        unit_instance_id: UnitInstanceId::from("u_fm"),
    }));
    assert!(!legal_cf.actions.contains(&LegalAction::AssignPvpDamageToUnit {
        unit_instance_id: UnitInstanceId::from("u_am"),
    }));

    // Granting Ice resistance to Fire Mages makes it resist ColdFire -> needs 8 (blocked at 4).
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mod_grant_ice"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: state.players[1].id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneUnit { unit_index: 0 },
        effect: ModifierEffect::GrantResistances {
            resistances: vec![ResistanceElement::Ice],
        },
        created_at_round: 1,
        created_by_player_id: state.players[1].id.clone(),
    });
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from("u_fm"),
        }));

    // Physical 8 wounds Guardian Golems (3 base + 1 Glory = 4, doubled = 8).
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 8,
            ..Default::default()
        },
    );
    let epoch = state.action_epoch;
    let res = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from("u_gg"),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[1].units[2].wounded);
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().remaining_damage, 0);
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpDamageAssigned {
            damage: 8,
            wounds: 1,
            fortitude_negated: false,
            ..
        }
    )));
}

#[test]
fn spent_unit_targetable_wounded_excluded_fortitude_lockout_and_cleanup() {
    let (mut state, mut undo) =
        setup_pvp_3p_or_2p(3, &[Hero::Arythea, Hero::Tovak], PvpDefenderAttendance::Partial, None);
    give_unit(&mut state, 1, "u_spent", UNIT_PEASANTS, 1, UnitState::Spent, false);
    give_unit(&mut state, 1, "u_wounded", UNIT_SCOUTS, 1, UnitState::Ready, true);
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: UnitInstanceId::from("u_spent"),
        is_used_this_round: false,
    });
    state.players[0]
        .skill_cooldowns
        .used_this_combat
        .push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));
    state.players[1]
        .skill_cooldowns
        .used_this_combat
        .push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));

    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 6,
            ..Default::default()
        },
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::AssignPvpDamageToUnit {
        unit_instance_id: UnitInstanceId::from("u_spent"),
    }));
    assert!(!legal.actions.contains(&LegalAction::AssignPvpDamageToUnit {
        unit_instance_id: UnitInstanceId::from("u_wounded"),
    }));

    // Banner of Fortitude negates wound, deducts 3 damage, flips banner, and locks out unit for this combat.
    let epoch = state.action_epoch;
    let res = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from("u_spent"),
        },
        epoch,
    )
    .unwrap();
    assert!(!state.players[1].units[0].wounded);
    assert!(state.players[1].units[0].used_resistance_this_combat);
    assert!(state.players[1].attached_banners[0].is_used_this_round);
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().remaining_damage, 3);
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpDamageAssigned {
            damage: 3,
            wounds: 0,
            fortitude_negated: true,
            ..
        }
    )));
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from("u_spent"),
        }));

    // Double pass in Melee finishes combat and resets used_resistance_this_combat + skill_cooldowns.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.pvp_combat.is_none());
    assert!(!state.players[1].units[0].used_resistance_this_combat);
    assert!(state.players[0].skill_cooldowns.used_this_combat.is_empty());
    assert!(state.players[1].skill_cooldowns.used_this_combat.is_empty());
}

#[test]
fn cumulative_knockout_ignores_modified_hand_limit_and_clears_on_partial_cleanup() {
    let (mut state, mut undo) =
        setup_pvp_3p_or_2p(4, &[Hero::Arythea, Hero::Tovak], PvpDefenderAttendance::Partial, None);
    state.players[1].level = 1; // printed hand limit = 5
    state.players[1].hand_limit = 6; // modified (e.g. Temporal Portal) — ignored for knockout!
    state.players[1].armor = 2;
    state.wound_pile_count = Some(10);

    // 2 wounds in RangedSiege
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::RangedSiege,
        0,
        ElementalValues {
            fire: 4,
            ..Default::default()
        },
    );
    for _ in 0..2 {
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, 0, &LegalAction::AssignPvpDamageToHero, epoch)
            .unwrap();
    }
    assert!(!state.players[1].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert_eq!(state.wound_pile_count, Some(8));

    // 4 more wounds available in Melee: 3rd cumulative triggers knockout (total 5), 4th still allowed (knocked_out=false).
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 8,
            ..Default::default()
        },
    );
    for step in 0..4 {
        let epoch = state.action_epoch;
        let res = apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignPvpDamageToHero,
            epoch,
        )
        .unwrap();
        let expected_ko_event = step == 2;
        assert!(res.events.iter().any(|e| matches!(
            e,
            GameEvent::PvpDamageAssigned { knocked_out, .. } if *knocked_out == expected_ko_event
        )));
        if step < 2 {
            assert!(undo.can_undo(), "non-knockout hero wound must remain undoable");
        } else if step == 2 {
            assert!(
                undo.is_checkpoint_active() && !undo.can_undo(),
                "knockout reveals private hand and must checkpoint undo"
            );
            assert!(
                !enumerate_legal_actions_with_undo(&state, 0, &undo)
                    .actions
                    .contains(&LegalAction::Undo),
                "Undo must not be offered after knockout reveal"
            );
        }
    }
    assert!(state.players[1].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert!(state.players[1].hand.iter().all(|c| c.as_str() == CARD_WOUND));
    assert_eq!(state.players[1].hand.len(), 6);
    assert!(state.pvp_combat.is_some(), "knockout must NOT end PvP combat");
    assert_eq!(state.wound_pile_count, Some(4));

    // Double pass clears KNOCKED_OUT on Partial cleanup.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(!state.players[1].flags.contains(PlayerFlags::KNOCKED_OUT));
}

#[test]
fn artifact_stealing_zones_wound_then_steal_mysterious_box_and_ranged_exclusion() {
    let (mut state, mut undo) =
        setup_pvp_3p_or_2p(5, &[Hero::Arythea, Hero::Tovak], PvpDefenderAttendance::Full, None);
    state.players[1].hand = vec![CardId::from(CARD_RUBY_RING)]; // unstealable
    state.players[1].deck = vec![CardId::from(CARD_BANNER_OF_GLORY)]; // unstealable
    state.players[1].discard = vec![CardId::from(CARD_RUBY_RING)]; // stealable
    give_unit(&mut state, 1, "u_peasants", UNIT_PEASANTS, 1, UnitState::Ready, false);
    give_unit(&mut state, 1, "u_scouts", UNIT_SCOUTS, 1, UnitState::Ready, false);
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: UnitInstanceId::from("u_peasants"),
        is_used_this_round: false,
    });
    // Mysterious Box as Banner attached to Scouts (unwounded initially).
    state.players[1].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
    state.players[1].mysterious_box_state = Some(MysteriousBoxState {
        revealed_artifact_id: CardId::from(CARD_RUBY_RING),
        used_as: MysteriousBoxUsage::Banner,
        played_card_from_hand_before_play: false,
    });
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
        unit_instance_id: UnitInstanceId::from("u_scouts"),
        is_used_this_round: false,
    });

    // RangedSiege excludes StealPvpArtifact and ForcePvpRetreat even with 10 damage.
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::RangedSiege,
        0,
        ElementalValues {
            fire: 10,
            ..Default::default()
        },
    );
    let ranged_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!ranged_legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::StealPvpArtifact { .. } | LegalAction::ForcePvpRetreat { .. })));
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::StealPvpArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
            location: PvpArtifactLocation::Discard,
            unit_instance_id: None,
        },
        epoch
    )
    .is_err());

    // Melee with 15 damage: initially only Discard Ruby Ring is stealable.
    // Non-attacker cannot steal.
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 15,
            ..Default::default()
        },
    );
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::StealPvpArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
            location: PvpArtifactLocation::Discard,
            unit_instance_id: None,
        },
        epoch
    )
    .is_err());
    let melee_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(melee_legal.actions.contains(&LegalAction::StealPvpArtifact {
        card_id: CardId::from(CARD_RUBY_RING),
        location: PvpArtifactLocation::Discard,
        unit_instance_id: None,
    }));
    assert!(!melee_legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::StealPvpArtifact { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_COURAGE || card_id.as_str() == CARD_MYSTERIOUS_BOX)));

    // Wound Peasants (3 dmg -> 12 left): Banner of Courage becomes stealable.
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from("u_peasants"),
        },
        epoch,
    )
    .unwrap();
    let steal_courage = LegalAction::StealPvpArtifact {
        card_id: CardId::from(CARD_BANNER_OF_COURAGE),
        location: PvpArtifactLocation::WoundedUnit,
        unit_instance_id: Some(UnitInstanceId::from("u_peasants")),
    };
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&steal_courage));
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &steal_courage, epoch).unwrap();
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().remaining_damage, 12 - PVP_ARTIFACT_STEAL_COST);
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_BANNER_OF_COURAGE));
    assert!(
        state.players[1]
            .attached_banners
            .iter()
            .all(|b| b.banner_id.as_str() != CARD_BANNER_OF_COURAGE),
        "Banner of Courage attachment must be removed from blocker"
    );
    assert!(undo.can_undo(), "aggressor StealPvpArtifact must be Save/undoable");

    // Wound Scouts (cost 2 -> 5 left) -> steal Mysterious Box once, returning revealed Ruby Ring to deck.
    let deck_len_before = state.decks.artifact_deck.len();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from("u_scouts"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().remaining_damage, 5);
    let steal_box = LegalAction::StealPvpArtifact {
        card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        location: PvpArtifactLocation::WoundedUnit,
        unit_instance_id: Some(UnitInstanceId::from("u_scouts")),
    };
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &steal_box, epoch).unwrap();
    assert_eq!(
        state.players[0]
            .discard
            .iter()
            .filter(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
            .count(),
        1
    );
    assert!(
        state.players[1]
            .attached_banners
            .iter()
            .all(|b| b.banner_id.as_str() != CARD_MYSTERIOUS_BOX),
        "Mysterious Box attachment must be removed from blocker"
    );
    assert!(state.players[1].play_area.iter().all(|c| c.as_str() != CARD_MYSTERIOUS_BOX));
    assert!(state.players[1].mysterious_box_state.is_none());
    assert_eq!(state.decks.artifact_deck.len(), deck_len_before + 1);
    assert_eq!(
        state.decks.artifact_deck.last().map(|c| c.as_str()),
        Some(CARD_RUBY_RING),
        "revealed artifact must return to artifact_deck"
    );

    // Mysterious Box in PlayArea: Basic is stealable; Powered and Unused are not (natural 5 dmg).
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 5,
            ..Default::default()
        },
    );
    for (usage, expected) in [
        (MysteriousBoxUsage::Basic, true),
        (MysteriousBoxUsage::Powered, false),
        (MysteriousBoxUsage::Unused, false),
    ] {
        state.players[1].play_area = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
        state.players[1].mysterious_box_state = Some(MysteriousBoxState {
            revealed_artifact_id: CardId::from(CARD_RUBY_RING),
            used_as: usage,
            played_card_from_hand_before_play: false,
        });
        let steal_pa = LegalAction::StealPvpArtifact {
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
            location: PvpArtifactLocation::PlayArea,
            unit_instance_id: None,
        };
        assert_eq!(
            enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&steal_pa),
            expected,
            "usage {usage:?}"
        );
    }
}

#[test]
fn forced_retreat_unmodified_costs_walls_and_safe_space_rules() {
    let (mut state, mut undo) = setup_pvp_3p_or_2p(
        6,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        PvpDefenderAttendance::Full,
        None,
    );
    state.time_of_day = TimeOfDay::Night;
    let combat_hex = HexCoord::new(1, 0);
    let swamp = HexCoord::new(2, 0); // Swamp Night unmodified cost = 5
    let lake = HexCoord::new(1, -1); // impassable
    let plains_ramp_adj = HexCoord::new(0, 1); // safe, adjacent to rampaging
    let ramp_hex = HexCoord::new(-1, 1);
    let walled_plains = HexCoord::new(2, -1); // Plains Night cost = 2 + 1 wall = 3
    let portal_hex = HexCoord::new(1, 1); // occupied by p2, open portal -> safe!

    state.map.hexes.insert(swamp.key(), make_hex(swamp, Terrain::Swamp, None));
    state.map.hexes.insert(lake.key(), make_hex(lake, Terrain::Lake, None));
    state.map.hexes.insert(plains_ramp_adj.key(), make_hex(plains_ramp_adj, Terrain::Plains, None));
    let mut rh = make_hex(ramp_hex, Terrain::Plains, None);
    rh.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    rh.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    state.map.hexes.insert(ramp_hex.key(), rh);
    state.map.hexes.insert(walled_plains.key(), make_hex(walled_plains, Terrain::Plains, None));
    state.map.walls.insert(HexEdge::new(combat_hex, walled_plains));
    state.map.hexes.insert(
        portal_hex.key(),
        make_hex(portal_hex, Terrain::Plains, Some(make_site(SiteType::Portal, false, None))),
    );
    state.players[2].position = Some(portal_hex);

    // TerrainCost / TerrainSafe modifiers on retreating player (player_1) MUST be ignored by ForcePvpRetreat.
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mod_swamp_1"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_FROST_BRIDGE),
            player_id: state.players[1].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::Specific(Terrain::Swamp),
            coordinate: None,
            amount: -4,
            minimum: 1,
            replace_cost: None,
        },
        created_at_round: 1,
        created_by_player_id: state.players[1].id.clone(),
    });
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mod_lake_safe"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_FROST_BRIDGE),
            player_id: state.players[1].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::TerrainSafe {
            terrain: TerrainOrAll::Specific(Terrain::Lake),
        },
        created_at_round: 1,
        created_by_player_id: state.players[1].id.clone(),
    });

    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, swamp), Some(5));
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, lake), None);
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, walled_plains), Some(3));
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, plains_ramp_adj), Some(2));
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, portal_hex), Some(2));

    // Destroyed city over impassable Lake has fixed unmodified move cost 2.
    state.scenario_config.destroyed_cities = true;
    state.map.hexes.get_mut(&lake.key()).unwrap().site =
        Some(make_site(SiteType::City, true, None));
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, lake), Some(2));
    state.map.hexes.get_mut(&lake.key()).unwrap().site = None;
    state.scenario_config.destroyed_cities = false;

    // Unconquered Keep / rival Keep / closed City / pursuing rampaging / Volkare / 3rd player on Plains are excluded.
    let origin = HexCoord::new(0, 0);
    state.map.hexes.get_mut(&origin.key()).unwrap().site = Some(make_site(SiteType::Keep, false, None));
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, origin), None);
    state.map.hexes.get_mut(&origin.key()).unwrap().site =
        Some(make_site(SiteType::Keep, true, Some(PlayerId::from("player_0"))));
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, origin), None);
    state.map.hexes.get_mut(&origin.key()).unwrap().site =
        Some(make_site(SiteType::City, true, None));
    state.scenario_config.cities_can_be_entered = false;
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, origin), None);
    state.scenario_config.cities_can_be_entered = true;
    state.map.hexes.get_mut(&origin.key()).unwrap().site = None;

    state.pursuing_enemies.push(PursuingEnemy {
        id: 1,
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
        enemy_id: EnemyId::from(ENEMY_PROWLERS),
        color: EnemyColor::Green,
        target_player_id: PlayerId::from("player_1"),
        coord: origin,
        is_flipped: false,
        rampaging_type: Some(RampagingEnemyType::OrcMarauder),
        from_setup_tile: false,
    });
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, origin), None);
    state.pursuing_enemies.clear();

    state.volkare = Some(VolkareState {
        position: Some(origin),
        movement_mode: VolkareMovementMode::Static,
        mana_die: ManaColor::Red,
        selected_tactic: None,
        round_order_token_flipped: false,
        is_defeated: false,
        army: None,
        deed_deck: Vec::new(),
        deed_discard: Vec::new(),
        indecisive_unit_marks: Vec::new(),
        extra_hero_skills: Vec::new(),
        slowdown_kills: 0,
        pending_turn: None,
    });
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, origin), None);
    state.volkare = None;

    state.players[2].position = Some(origin);
    assert_eq!(validate_retreat_destination(&state, 1, combat_hex, origin), None);

    // Execute retreat onto plains adjacent to rampaging enemy — must emit PlayerMoved + PvpForcedRetreat + PvpCombatEnded without provoking.
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 3,
            ..Default::default()
        },
    );
    let epoch = state.action_epoch;
    let res = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ForcePvpRetreat {
            destination: plains_ramp_adj,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert!(state.pvp_combat.is_none());
    assert!(undo.is_checkpoint_active() && !undo.can_undo(), "ForcePvpRetreat must checkpoint undo");
    assert!(state.combat.is_none(), "forced retreat must not provoke rampaging");
    assert_eq!(state.players[1].position, Some(plains_ramp_adj));
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PlayerMoved { player_id, from, to }
            if player_id.as_str() == "player_1" && *from == combat_hex && *to == plains_ramp_adj
    )));
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpForcedRetreat { damage_spent: 2, .. }
    )));
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpCombatEnded { outcome: PvpCombatOutcome::VictoryByRetreat, .. }
    )));
}

#[test]
fn fame_matrix_keep_capture_and_partial_vs_full_defender_victor() {
    let (base, _) = setup_pvp_3p_or_2p(
        7,
        &[Hero::Arythea, Hero::Tovak],
        PvpDefenderAttendance::Full,
        Some(make_site(SiteType::Keep, true, Some(PlayerId::from("player_1")))),
    );
    // Pure Fame matrix checks
    let mut v = base.players[0].clone();
    let mut l = base.players[1].clone();
    v.level = 2; l.level = 4; assert_eq!(calculate_pvp_fame(&v, &l), 5);
    v.level = 3; l.level = 4; assert_eq!(calculate_pvp_fame(&v, &l), 3);
    v.level = 4; l.level = 4; v.fame = 14; l.fame = 18; assert_eq!(calculate_pvp_fame(&v, &l), 1);
    v.level = 4; l.level = 4; v.fame = 18; l.fame = 18; assert_eq!(calculate_pvp_fame(&v, &l), 0);
    v.level = 4; l.level = 4; v.fame = 20; l.fame = 18; assert_eq!(calculate_pvp_fame(&v, &l), 0);
    v.level = 5; l.level = 3; assert_eq!(calculate_pvp_fame(&v, &l), 0);

    // Aggressor (lvl 2) captures Defender's (lvl 4) Keep -> +5 Fame & Keep ownership transfers.
    let mut state = base;
    let mut undo = UndoStack::new();
    let combat_hex = HexCoord::new(1, 0);
    let retreat_hex = HexCoord::new(2, 0);
    state.map.hexes.insert(retreat_hex.key(), make_hex(retreat_hex, Terrain::Plains, None));
    state.players[0].level = 2;
    state.players[0].fame = 3;
    state.players[1].level = 4;
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 4,
            ..Default::default()
        },
    );
    let epoch = state.action_epoch;
    let res = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ForcePvpRetreat {
            destination: retreat_hex,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].fame, 8);
    let keep_hex = state.map.hexes.get(&combat_hex.key()).unwrap();
    assert_eq!(
        keep_hex.site.as_ref().unwrap().owner.as_ref().map(|p| p.as_str()),
        Some("player_0")
    );
    assert_eq!(keep_hex.shield_tokens, vec![PlayerId::from("player_0")]);
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpCombatEnded {
            outcome: PvpCombatOutcome::VictoryByRetreat,
            fame_gained: 5,
            keep_transferred: true,
            ..
        }
    )));
    assert!(state.pending_cooperative_assault_end_turn.is_some());
    assert!(state.players[1].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));

    // Partial Defender (lvl 3, fame 13) defeats Aggressor (lvl 3, fame 15) on Defender's Keep:
    // +1 Fame crosses level 4 threshold (14) WITHOUT mid-combat level-up; Keep stays Defender's.
    let (mut state_p, mut undo_p) = setup_pvp_3p_or_2p(
        8,
        &[Hero::Arythea, Hero::Tovak],
        PvpDefenderAttendance::Partial,
        Some(make_site(SiteType::Keep, true, Some(PlayerId::from("player_1")))),
    );
    state_p.players[0].level = 3;
    state_p.players[0].fame = 15;
    state_p.players[1].level = 3;
    state_p.players[1].fame = 13;
    let origin = HexCoord::new(0, 0);
    enter_assign_damage(
        &mut state_p,
        PvpCombatPhase::Melee,
        1,
        ElementalValues {
            physical: 4,
            ..Default::default()
        },
    );
    let epoch = state_p.action_epoch;
    let def_res = apply_checked_action(
        &mut state_p,
        &mut undo_p,
        1,
        &LegalAction::ForcePvpRetreat {
            destination: origin,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert!(def_res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpCombatEnded {
            outcome: PvpCombatOutcome::VictoryByRetreat,
            fame_gained: 1,
            keep_transferred: false,
            ..
        }
    )));
    assert_eq!(state_p.players[1].fame, 14);
    assert_eq!(state_p.players[1].level, 3, "level-up must wait until regular EndTurn");
    assert!(!state_p.players[1].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert_eq!(
        state_p
            .map
            .hexes
            .get(&combat_hex.key())
            .unwrap()
            .site
            .as_ref()
            .unwrap()
            .owner
            .as_ref()
            .map(|p| p.as_str()),
        Some("player_1")
    );
}

#[test]
fn draw_withdrawal_both_pass_orders_event_dedup_and_unsafe_origin_forced_withdrawal() {
    for aggressor_passes_second in [false, true] {
        let (mut state, mut undo) = setup_pvp_3p_or_2p(
            9,
            &[Hero::Arythea, Hero::Tovak],
            PvpDefenderAttendance::Partial,
            Some(make_site(SiteType::Keep, true, Some(PlayerId::from("player_1")))),
        );
        let safe = HexCoord::new(-1, 0);
        let lake = HexCoord::new(0, 0);
        let combat_hex = HexCoord::new(1, 0);
        state.map.hexes.get_mut(&combat_hex.key()).unwrap().shield_tokens =
            vec![PlayerId::from("player_1")];
        state.map.hexes.insert(safe.key(), make_hex(safe, Terrain::Plains, None));
        state.map.hexes.insert(lake.key(), make_hex(lake, Terrain::Lake, None));
        state.players[0].turn_move_history = vec![safe, lake, combat_hex];
        state.pvp_combat.as_mut().unwrap().aggressor_origin = Some(lake);
        state.pvp_combat.as_mut().unwrap().phase = PvpCombatPhase::Melee;
        state.pvp_combat.as_mut().unwrap().sub_phase = PvpSubPhase::Attack;

        let (first, second) = if aggressor_passes_second { (1, 0) } else { (0, 1) };
        state.pvp_combat.as_mut().unwrap().current_attacker_id =
            Some(state.players[first].id.clone());

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, first, &LegalAction::EndCombatPhase, epoch).unwrap();
        let epoch = state.action_epoch;
        let res = apply_legal_action(&mut state, &mut undo, second, &LegalAction::EndCombatPhase, epoch)
            .unwrap();

        assert!(state.pvp_combat.is_none());
        let keep_hex = state.map.hexes.get(&combat_hex.key()).unwrap();
        assert_eq!(
            keep_hex.site.as_ref().unwrap().owner.as_ref().map(|p| p.as_str()),
            Some("player_1"),
            "Draw must not transfer Keep ownership"
        );
        assert_eq!(keep_hex.shield_tokens, vec![PlayerId::from("player_1")]);
        assert_eq!(state.players[0].position, Some(lake));
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 0, "no immediate Wound on draw withdrawal");
        assert!(!res.events.iter().any(|e| matches!(e, GameEvent::FameGained { .. })));

        // Exactly ONE PlayerMoved(player_0) strictly before PvpCombatEnded(Draw).
        let moved_positions: Vec<usize> = res
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                GameEvent::PlayerMoved { player_id, from, to }
                    if player_id.as_str() == "player_0" && *from == combat_hex && *to == lake =>
                {
                    Some(i)
                }
                _ => None,
            })
            .collect();
        let ended_pos = res
            .events
            .iter()
            .position(|e| {
                matches!(
                    e,
                    GameEvent::PvpCombatEnded {
                        outcome: PvpCombatOutcome::Draw,
                        fame_gained: 0,
                        aggressor_withdrew_to: Some(c),
                        ..
                    } if *c == lake
                )
            })
            .expect("PvpCombatEnded(Draw) emitted");
        assert_eq!(moved_positions.len(), 1, "PlayerMoved must not be duplicated");
        assert!(moved_positions[0] < ended_pos, "PlayerMoved must precede PvpCombatEnded");

        // Ending Aggressor's turn on unsafe Lake backtracks lake -> safe with 1 Wound.
        state.players[0].deck.clear();
        state.players[0].hand.clear();
        let _ = end_turn(&mut state, 0).unwrap();
        assert_eq!(state.players[0].position, Some(safe));
        assert!(
            state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "Forced Withdrawal must add 1 Wound to Aggressor's hand"
        );
    }
}

#[test]
fn pvp_forced_retreat_transfers_ownable_mage_tower_in_conquer_and_hold_only() {
    // 1. Conquer and Hold (mage_towers_are_ownable == true): entering an opponent's occupied
    // Mage Tower triggers PvP, and forcing the owner to retreat transfers site.owner and
    // hex.shield_tokens to the victor (making the tower a safe space for the victor).
    let mut ch_state = create_multiplayer_game(
        17,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::conquer_and_hold_2p(),
        mk_data::scenarios::SCENARIO_CONQUER_AND_HOLD_2P,
    );
    place_initial_tiles(&mut ch_state);
    ch_state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = ch_state.players[0].id.clone();
    let p1_id = ch_state.players[1].id.clone();
    ch_state.current_player_index = ch_state
        .turn_order
        .iter()
        .position(|id| *id == p0_id)
        .unwrap() as u32;
    for p in &mut ch_state.players {
        p.pending = Default::default();
        p.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        p.deck = vec![CardId::from(CARD_MARCH)];
    }

    let origin = HexCoord::new(0, 0);
    let tower_hex = HexCoord::new(1, 0);
    let retreat_hex = HexCoord::new(2, 0);
    ch_state
        .map
        .hexes
        .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
    let mut tower = make_hex(
        tower_hex,
        Terrain::Plains,
        Some(make_site(SiteType::MageTower, true, Some(p1_id.clone()))),
    );
    tower.shield_tokens = vec![p1_id.clone()];
    ch_state.map.hexes.insert(tower_hex.key(), tower);
    ch_state
        .map
        .hexes
        .insert(retreat_hex.key(), make_hex(retreat_hex, Terrain::Plains, None));

    ch_state.players[0].position = Some(origin);
    ch_state.players[0].move_points = 4;
    ch_state.players[1].position = Some(tower_hex);

    mk_engine::movement::execute_move(&mut ch_state, 0, tower_hex)
        .expect("moving onto rival-owned occupied Mage Tower should start PvP");
    assert!(ch_state.pvp_combat.is_some());

    let mut ch_undo = UndoStack::new();
    let epoch = ch_state.action_epoch;
    apply_legal_action(
        &mut ch_state,
        &mut ch_undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
        epoch,
    )
    .unwrap();
    enter_assign_damage(
        &mut ch_state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 4,
            ..Default::default()
        },
    );
    let epoch = ch_state.action_epoch;
    apply_checked_action(
        &mut ch_state,
        &mut ch_undo,
        0,
        &LegalAction::ForcePvpRetreat {
            destination: retreat_hex,
            cost: 2,
        },
        epoch,
    )
    .unwrap();

    let captured_hex = ch_state.map.hexes.get(&tower_hex.key()).unwrap();
    assert_eq!(
        captured_hex.site.as_ref().unwrap().owner.as_ref(),
        Some(&p0_id),
        "Conquer and Hold Mage Tower ownership must transfer to PvP victor"
    );
    assert_eq!(
        captured_hex.shield_tokens,
        vec![p0_id.clone()],
        "Conquer and Hold Mage Tower shield token must transfer to PvP victor"
    );
    assert!(
        mk_engine::movement::is_safe_space(&ch_state, 0, tower_hex),
        "Captured Mage Tower must be a safe space for the victor"
    );

    // 2. Standard scenario (mage_towers_are_ownable == false): conquered Mage Tower keeps
    // its original conqueror's shield and owner even if that player is forced to retreat in PvP.
    let (mut std_state, mut std_undo) = setup_pvp_3p_or_2p(
        19,
        &[Hero::Arythea, Hero::Tovak],
        PvpDefenderAttendance::Full,
        None,
    );
    let std_p1 = std_state.players[1].id.clone();
    let std_tower_hex = std_state.map.hexes.get_mut(&tower_hex.key()).unwrap();
    std_tower_hex.site = Some(make_site(SiteType::MageTower, true, Some(std_p1.clone())));
    std_tower_hex.shield_tokens = vec![std_p1.clone()];
    std_state
        .map
        .hexes
        .insert(retreat_hex.key(), make_hex(retreat_hex, Terrain::Plains, None));
    assert!(!std_state.scenario_config.mage_towers_are_ownable);

    enter_assign_damage(
        &mut std_state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 4,
            ..Default::default()
        },
    );
    let epoch = std_state.action_epoch;
    apply_checked_action(
        &mut std_state,
        &mut std_undo,
        0,
        &LegalAction::ForcePvpRetreat {
            destination: retreat_hex,
            cost: 2,
        },
        epoch,
    )
    .unwrap();

    let std_hex = std_state.map.hexes.get(&tower_hex.key()).unwrap();
    assert_eq!(
        std_hex.site.as_ref().unwrap().owner.as_ref(),
        Some(&std_p1),
        "Non-ownable Mage Tower must not transfer ownership on PvP forced retreat"
    );
    assert_eq!(
        std_hex.shield_tokens,
        vec![std_p1],
        "Non-ownable Mage Tower shield token must not transfer on PvP forced retreat"
    );
}

#[test]
fn pvp_attacker_can_assign_damage_to_defender_unit_under_units_cannot_absorb_damage() {
    const DEFENDER_UNIT: &str = "def_peasants";
    const MOD_NO_ABSORB: &str = "mod_pvp_into_the_heat";

    let (mut state, mut undo) = setup_pvp_3p_or_2p(
        42,
        &[Hero::Arythea, Hero::Tovak],
        PvpDefenderAttendance::Full,
        None,
    );
    give_unit(&mut state, 1, DEFENDER_UNIT, UNIT_PEASANTS, 1, UnitState::Ready, false);
    let def_pid = state.players[1].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_NO_ABSORB),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_INTO_THE_HEAT),
            player_id: def_pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::UnitsCannotAbsorbDamage,
        },
        created_at_round: state.round,
        created_by_player_id: def_pid,
    });
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        0,
        ElementalValues {
            physical: 3,
            ..Default::default()
        },
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::AssignPvpDamageToUnit { unit_instance_id }
                if unit_instance_id.as_str() == DEFENDER_UNIT
        )),
        "PvP attacker must still be able to target defender's unit under UnitsCannotAbsorbDamage, got {:?}",
        legal.actions
    );
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from(DEFENDER_UNIT),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[1].units[0].wounded);
}

#[test]
fn blitz_fame_per_level_crossed_partial_pvp_defender_final_round_scores_bonus() {
    let mut state = create_multiplayer_game(
        19,
        &[Hero::Arythea, Hero::Tovak],
        blitz_conquest_2p(),
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round = state.scenario_config.total_rounds;
    state.time_of_day = TimeOfDay::Night;
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == "player_0")
        .unwrap() as u32;
    for p in &mut state.players {
        p.pending = Default::default();
    }

    let origin = HexCoord::new(0, 0);
    let combat_hex = HexCoord::new(1, 0);
    state
        .map
        .hexes
        .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
    state
        .map
        .hexes
        .insert(combat_hex.key(), make_hex(combat_hex, Terrain::Plains, None));

    // P0: Level 4 (Fame 14), moves onto combat_hex to initiate PvP.
    state.players[0].position = Some(combat_hex);
    state.players[0].last_move_from = Some(origin);
    state.players[0].turn_move_history = vec![origin, combat_hex];
    state.players[0].fame = 14;
    state.players[0].level = 4;
    state.players[0].armor = 3;
    state.players[0].hand_limit = 5;
    state.players[0].command_tokens = 2;
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];

    // P1: Level 1 (Fame 2), last card in hand and empty deck.
    state.players[1].position = Some(combat_hex);
    state.players[1].fame = 2;
    state.players[1].level = 1;
    state.players[1].armor = 2;
    state.players[1].hand_limit = 5;
    state.players[1].command_tokens = 1;
    state.players[1].hand = vec![CardId::from(CARD_RAGE)];
    state.players[1].deck.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: PlayerId::from("player_1"),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();

    // P1 spends their last card during Partial Attendance and forces P0 to retreat (+7 PvP Fame: 2 -> 9).
    let last_card = state.players[1].hand.pop().unwrap();
    state.players[1].play_area.push(last_card);
    enter_assign_damage(
        &mut state,
        PvpCombatPhase::Melee,
        1,
        ElementalValues {
            physical: 4,
            ..Default::default()
        },
    );
    let epoch = state.action_epoch;
    let retreat_res = apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ForcePvpRetreat {
            destination: origin,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert!(retreat_res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpCombatEnded {
            outcome: PvpCombatOutcome::VictoryByRetreat,
            fame_gained: 7,
            ..
        }
    )));
    assert_eq!(
        state.players[1].fame, 11,
        "Partial-Attendance PvP cleanup must flush +2 Blitz bonus Fame immediately"
    );
    assert_eq!(
        state.players[1].level, 1,
        "Partial Attendance must not trigger premature stat/skill level-up"
    );
    assert_eq!(state.players[1].armor, 2);
    assert_eq!(state.players[1].hand_limit, 5);
    assert_eq!(state.players[1].command_tokens, 1);
    assert!(state.players[1].skills.is_empty());
    assert!(state.players[1].pending.active.is_none());
    assert!(state.players[1].pending.deferred.is_empty());

    // P0 ends turn -> P1 has empty hand & deck so must AnnounceEndOfRound -> P0 takes final turn -> Game Ends.
    end_turn(&mut state, 0).unwrap();
    let legal_p1 = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert_eq!(legal_p1.actions, vec![LegalAction::AnnounceEndOfRound]);
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &LegalAction::AnnounceEndOfRound, epoch)
        .unwrap();

    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    end_turn(&mut state, 0).unwrap();
    assert!(state.game_ended, "Final round must end the game");

    let score = state.final_score_result.as_ref().unwrap();
    let p1_score = score
        .player_results
        .iter()
        .find(|r| r.player_id == "player_1")
        .unwrap();
    assert_eq!(
        p1_score.base_score, 11,
        "Blitz crossing L2 (3) and L3 (8) from 2 -> 9 must award +2 bonus Fame for base score 11"
    );
    assert_eq!(state.players[1].fame, 11);
}
