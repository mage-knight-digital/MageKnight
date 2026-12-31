//! Integration tests for PvP Ranged & Siege (`#454`) and Melee (`#455`) combat phases.

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_FIREBALL, CARD_ICE_SHIELD, CARD_MARCH, CARD_OFFERING,
    CARD_RAGE, CARD_SWIFTNESS,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
use mk_data::skills::{
    SKILL_ARYTHEA_MOTIVATION, SKILL_KRANG_BATTLE_FRENZY, SKILL_KRANG_PUPPET_MASTER,
    SKILL_TOVAK_SHIELD_MASTERY,
};
use mk_data::tactics::TACTIC_THE_RIGHT_MOMENT;
use mk_data::units::{UNIT_CATAPULTS, UNIT_UTEM_SWORDSMEN};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::card_play::{play_card_sideways, CardPlayError};
use mk_engine::client_state::to_client_state;
use mk_engine::combat_resolution::{
    calculate_effective_pvp_block, is_block_efficient_against_elements,
};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::pvp::{
    advance_after_pvp_damage_assignment, evaluate_pvp_block, finish_pvp_combat_draw,
    pvp_eligible_attack_elements, set_pvp_swiftness_removed,
};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, Element, Hero, ManaColor, PvpCombatPhase, PvpDefenderAttendance, PvpSubPhase,
    RoundPhase, SidewaysAs, SiteType, Terrain, TileId, TimeOfDay, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, EnemyId, ModifierId, PlayerId, SkillId, TacticId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, CombatValueType, ModifierDuration, ModifierEffect, ModifierScope,
    ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, PendingTacticDecision};
use mk_types::state::{
    ElementalValues, HexState, InteractiveSkillPlacement, InteractiveSkillPayload, KeptEnemyToken,
    ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit, Site,
};

fn setup_pvp_in_ranged_siege(
    seed: u32,
    fortified: bool,
    attendance: PvpDefenderAttendance,
) -> (mk_types::state::GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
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
    }

    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let hex = state.map.hexes.entry(target.key()).or_insert_with(|| HexState {
        coord: target,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        enemies: ArrayVec::new(),
        rampaging_enemies: ArrayVec::new(),
        shield_tokens: Vec::new(),
        ruins_token: None,
    });
    hex.terrain = Terrain::Plains;
    hex.site = fortified.then(|| Site {
        site_type: SiteType::Keep,
        owner: Some(PlayerId::from("player_1")),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        is_secret: false,
        deep_mine_colors: None,
    });

    state.players[0].position = Some(origin);
    state.players[0].last_move_from = Some(origin);
    state.players[0].position = Some(target);
    state.players[1].position = Some(target);
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];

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

fn push_player_modifier(
    state: &mut mk_types::state::GameState,
    player_idx: usize,
    id: &str,
    effect: ModifierEffect,
    duration: ModifierDuration,
) {
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: pid.clone(),
        },
        duration,
        scope: ModifierScope::SelfScope,
        effect,
        created_at_round: state.round,
        created_by_player_id: pid,
    });
}

fn set_exact_mana(state: &mut mk_types::state::GameState, player_idx: usize, colors: &[ManaColor]) {
    state.source.dice.clear();
    state.players[player_idx].crystals = Default::default();
    state.players[player_idx].pure_mana = colors
        .iter()
        .map(|&color| ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        })
        .collect();
}

fn give_mana(state: &mut mk_types::state::GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn resolve_any_choice(
    state: &mut mk_types::state::GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    choice_index: usize,
) {
    if state.players[player_idx].pending.has_active() {
        let epoch = state.action_epoch;
        apply_checked_action(
            state,
            undo,
            player_idx,
            &LegalAction::ResolveChoice { choice_index },
            epoch,
        )
        .unwrap();
    }
}

fn give_unit(
    state: &mut mk_types::state::GameState,
    player_idx: usize,
    instance_id: &str,
    unit_id: &str,
    level: u8,
) {
    state.players[player_idx].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
        poisoned: false,
    });
}

#[test]
fn block_efficiency_and_rulebook_examples() {
    let fire_4 = ElementalValues {
        fire: 4,
        ..Default::default()
    };
    let ice_4 = ElementalValues {
        ice: 4,
        ..Default::default()
    };
    let phys_7 = ElementalValues {
        physical: 7,
        ..Default::default()
    };

    // Rulebook p.11: Fire Ranged 4 vs Ice Block 4 (efficient, 2:1) -> remaining 2.
    let ev1 = evaluate_pvp_block(&fire_4, &ice_4, &ElementalValues::default(), true);
    assert_eq!(ev1.effective_block, 4);
    assert_eq!(ev1.damage_reduction, 2);
    assert_eq!(ev1.remaining_damage, 2);

    // Rulebook p.11: Fire Ranged 4 vs Physical Block 7 (inefficient, 2:1) -> 7/2 = 3, 3/2 = 1 -> remaining 3.
    let ev2 = evaluate_pvp_block(&fire_4, &phys_7, &ElementalValues::default(), true);
    assert_eq!(ev2.effective_block, 3);
    assert_eq!(ev2.damage_reduction, 1);
    assert_eq!(ev2.remaining_damage, 3);

    // Multi-element: Fire 3 + Ice 2 -> Fire block is efficient vs Ice; Physical block is inefficient vs both.
    let fire_ice = ElementalValues {
        fire: 3,
        ice: 2,
        ..Default::default()
    };
    assert!(is_block_efficient_against_elements(Element::Fire, &fire_ice));
    assert!(!is_block_efficient_against_elements(Element::Physical, &fire_ice));
    assert_eq!(
        calculate_effective_pvp_block(
            &ElementalValues {
                fire: 4,
                ..Default::default()
            },
            &fire_ice,
        ),
        4
    );
    let ev3 = evaluate_pvp_block(
        &fire_ice,
        &ElementalValues {
            fire: 4,
            ..Default::default()
        },
        &ElementalValues::default(),
        true,
    );
    assert_eq!(ev3.remaining_damage, 3);
    let ev4 = evaluate_pvp_block(
        &fire_ice,
        &ElementalValues {
            physical: 4,
            ..Default::default()
        },
        &ElementalValues::default(),
        true,
    );
    assert_eq!(ev4.effective_block, 2);
    assert_eq!(ev4.damage_reduction, 1);
    assert_eq!(ev4.remaining_damage, 4);

    // swift_block_elements count 1:1 even when is_swift_like == true.
    let ev_swift = evaluate_pvp_block(&fire_4, &ElementalValues::default(), &ice_4, true);
    assert_eq!(ev_swift.damage_reduction, 4);
    assert_eq!(ev_swift.remaining_damage, 0);

    // swiftness_removed / Melee: full 1:1 reduction.
    let ev_full = evaluate_pvp_block(&fire_4, &ice_4, &ElementalValues::default(), false);
    assert_eq!(ev_full.damage_reduction, 4);
    assert_eq!(ev_full.remaining_damage, 0);
}

#[test]
fn ranged_siege_defender_first_alternation_and_double_pass_to_melee() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(1, false, PvpDefenderAttendance::Full);

    // Defender (player_1) starts RangedSiege Attack.
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.phase, PvpCombatPhase::RangedSiege);
    assert_eq!(pvp.sub_phase, PvpSubPhase::Attack);
    assert_eq!(
        pvp.current_attacker_id.as_ref().map(|p| p.as_str()),
        Some("player_1")
    );
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .is_empty());
    assert!(enumerate_legal_actions_with_undo(&state, 1, &undo)
        .actions
        .contains(&LegalAction::EndCombatPhase));

    // Defender passes (consecutive_passes = 1) -> Aggressor becomes attacker.
    let epoch = state.action_epoch;
    let res =
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpAttackPassed { player_id, consecutive_passes: 1, .. }
            if player_id.as_str() == "player_1"
    )));
    assert_eq!(
        state
            .pvp_combat
            .as_ref()
            .unwrap()
            .current_attacker_id
            .as_ref()
            .map(|p| p.as_str()),
        Some("player_0")
    );

    // Aggressor plays Fireball basic (Fire Ranged 5) and commits (resets consecutive_passes = 0).
    state.players[0].hand = vec![CardId::from(CARD_FIREBALL)];
    set_exact_mana(&mut state, 0, &[ManaColor::Red]);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.consecutive_passes, 0);
    assert_eq!(pvp.sub_phase, PvpSubPhase::Block);
    assert_eq!(pvp.pending_attack.as_ref().unwrap().total_attack, 5);

    // Verify client projection includes pending_attack, swiftness_removed, consecutive_passes.
    let client = to_client_state(&state, &PlayerId::from("player_1"));
    let client_pvp = client.pvp_combat.expect("client pvp_combat present");
    assert_eq!(client_pvp.consecutive_passes, 0);
    assert!(!client_pvp.swiftness_removed);
    assert_eq!(client_pvp.pending_attack.as_ref().unwrap().total_attack, 5);

    // Defender removes Swiftness and blocks with Ice 5 (Ice Shield basic + Ice 2) -> remaining 0, Defender attacks.
    set_pvp_swiftness_removed(&mut state);
    state.players[1].hand = vec![CardId::from(CARD_ICE_SHIELD)];
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ICE_SHIELD),
        },
        epoch,
    )
    .unwrap();
    state.players[1].combat_accumulator.block += 2;
    state.players[1].combat_accumulator.block_elements.ice += 2;
    let epoch = state.action_epoch;
    let block_res =
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(block_res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpBlockResolved { remaining_damage: 0, swiftness_removed: true, .. }
    )));
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.sub_phase, PvpSubPhase::Attack);
    assert_eq!(pvp.pending_attack, None);
    assert!(!pvp.swiftness_removed);
    assert_eq!(
        pvp.current_attacker_id.as_ref().map(|p| p.as_str()),
        Some("player_1")
    );

    // Double pass: Defender passes, then Aggressor passes -> transitions to Melee with Aggressor first.
    state.players[0].combat_accumulator.attack.normal = 3;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    let to_melee =
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(to_melee.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpPhaseChanged {
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::Attack,
            active_player_id,
        } if active_player_id.as_str() == "player_0"
    )));
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.phase, PvpCombatPhase::Melee);
    assert_eq!(pvp.consecutive_passes, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
}

#[test]
fn fortified_site_is_asymmetric_siege_only_for_aggressor() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(2, true, PvpDefenderAttendance::Full);

    // Defender attacking out of fortified Keep CAN use Ranged (Swiftness powered).
    state.players[1].hand = vec![CardId::from(CARD_SWIFTNESS)];
    give_mana(&mut state, 1, ManaColor::White);
    let def_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(def_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS
    )));

    // Pass to Aggressor.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Aggressor attacking fortified Keep CANNOT use Ranged cards or Ranged Move->Attack conversion.
    // Set Night + Red + Black so powered Fireball (Siege Fire 8) is payable.
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_FIREBALL)];
    state.players[0].move_points = 2;
    set_exact_mana(&mut state, 0, &[ManaColor::White, ManaColor::Red, ManaColor::Black]);
    push_player_modifier(
        &mut state,
        0,
        "mod_ranged_conv",
        ModifierEffect::MoveToAttackConversion {
            attack_type: CombatValueType::Ranged,
            cost_per_point: 1,
        },
        ModifierDuration::Combat,
    );
    let agg_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!agg_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS
    )));
    assert!(agg_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FIREBALL
    )));
    assert!(!agg_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::ConvertMoveToAttack {
            attack_type: CombatValueType::Ranged,
            ..
        }
    )));

    // Direct apply of Ranged conversion is also rejected.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ConvertMoveToAttack {
            move_points: 1,
            attack_type: CombatValueType::Ranged,
        },
        epoch,
    )
    .is_err());

    // IgnoreFortification unlocks Ranged for the aggressor.
    push_player_modifier(
        &mut state,
        0,
        "mod_ignore_fort",
        ModifierEffect::RuleOverride {
            rule: RuleOverride::IgnoreFortification,
        },
        ModifierDuration::Combat,
    );
    let unlocked_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(unlocked_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS
    )));
    assert!(unlocked_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::ConvertMoveToAttack {
            attack_type: CombatValueType::Ranged,
            ..
        }
    )));
}

#[test]
fn sideways_blocked_in_ranged_siege_attack_but_allowed_in_block() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(3, false, PvpDefenderAttendance::Full);

    // Even with TransformAttacksColdFire + AddSiegeToAttacks, sideways Attack is blocked in RangedSiege.
    push_player_modifier(
        &mut state,
        1,
        "mod_coldfire",
        ModifierEffect::TransformAttacksColdFire,
        ModifierDuration::Combat,
    );
    push_player_modifier(
        &mut state,
        1,
        "mod_add_siege",
        ModifierEffect::AddSiegeToAttacks,
        ModifierDuration::Combat,
    );
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardSideways { .. })));
    assert_eq!(
        play_card_sideways(&mut state, 1, 0, SidewaysAs::Attack),
        Err(CardPlayError::SidewaysNotAllowed)
    );
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Attack,
        },
        epoch,
    )
    .is_err());

    // Play Swiftness powered (Ranged 3) through real pipeline with AddSiegeToAttacks active:
    // MUST NOT double-count to 6!
    state.players[1].hand = vec![CardId::from(CARD_SWIFTNESS)];
    set_exact_mana(&mut state, 1, &[ManaColor::White]);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        pvp_eligible_attack_elements(&state, state.pvp_combat.as_ref().unwrap(), 1).total(),
        3
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ResolveAttack, epoch).unwrap();

    // In Block, sideways Block IS legal for player_0.
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let block_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(block_legal.actions.contains(&LegalAction::PlayCardSideways {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
        sideways_as: SidewaysAs::Block,
    }));
}

#[test]
fn melee_sideways_physical_flips_efficiency_add_siege_no_double_and_advance_hook() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(4, true, PvpDefenderAttendance::Full);

    // Double pass to Melee (Aggressor starts; fortification ignored).
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::Melee
    );

    // AddSiegeToAttacks + Rage basic (Melee 2) via real pipeline must NOT double-count to 4.
    push_player_modifier(
        &mut state,
        0,
        "mod_add_siege_melee",
        ModifierEffect::AddSiegeToAttacks,
        ModifierDuration::Combat,
    );
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
        epoch,
    )
    .unwrap();
    resolve_any_choice(&mut state, &mut undo, 0, 0);
    assert_eq!(
        pvp_eligible_attack_elements(&state, state.pvp_combat.as_ref().unwrap(), 0).total(),
        2
    );
    // DoublePhysicalAttacks doubles physical once (2 -> 4).
    push_player_modifier(
        &mut state,
        0,
        "mod_double_phys",
        ModifierEffect::DoublePhysicalAttacks,
        ModifierDuration::Combat,
    );
    assert_eq!(
        pvp_eligible_attack_elements(&state, state.pvp_combat.as_ref().unwrap(), 0).physical,
        4
    );

    // Reset; test Fireball basic (Fire 5) + sideways Physical 1 -> Physical Block 6 fully blocks 1:1.
    state.active_modifiers.clear();
    state.players[0].combat_accumulator = Default::default();
    state.players[0].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_MARCH)];
    set_exact_mana(&mut state, 0, &[ManaColor::Red]);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(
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
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    let pending = state
        .pvp_combat
        .as_ref()
        .unwrap()
        .pending_attack
        .as_ref()
        .unwrap();
    assert_eq!(pending.elements.fire, 5);
    assert_eq!(pending.elements.physical, 1);
    assert!(pending.is_melee);

    state.players[1].combat_accumulator.block = 6;
    state.players[1].combat_accumulator.block_elements.physical = 6;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.sub_phase, PvpSubPhase::Attack);
    assert_eq!(
        pvp.current_attacker_id.as_ref().map(|p| p.as_str()),
        Some("player_1")
    );

    // Contrast: pure Fireball basic (Fire 5) vs Physical Block 3 -> inefficient (3/2 = 1), remaining 4 -> AssignDamage.
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    set_exact_mana(&mut state, 1, &[ManaColor::Red]);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ResolveAttack, epoch).unwrap();
    state.players[0].combat_accumulator.block = 3;
    state.players[0].combat_accumulator.block_elements.physical = 3;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.sub_phase, PvpSubPhase::AssignDamage);
    assert_eq!(pvp.pending_attack.as_ref().unwrap().remaining_damage, 4);
    assert_eq!(pvp.pending_attack.as_ref().unwrap().block_applied, 1);

    // Test advance_after_pvp_damage_assignment contract consumed by PR 3 (#456).
    let events = advance_after_pvp_damage_assignment(&mut state);
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::PvpPhaseChanged {
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::Attack,
            active_player_id,
        } if active_player_id.as_str() == "player_0"
    )));
    let pvp = state.pvp_combat.as_ref().unwrap();
    assert_eq!(pvp.pending_attack, None);
    assert!(!pvp.swiftness_removed);
    assert!(pvp.current_attack_unit_ids.is_empty());
    assert_eq!(pvp.sub_phase, PvpSubPhase::Attack);
    assert_eq!(
        pvp.current_attacker_id.as_ref().map(|p| p.as_str()),
        Some("player_0")
    );
}

#[test]
fn contributing_unit_recorded_and_defender_out_of_turn_tools_work() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(5, false, PvpDefenderAttendance::Full);

    // Give Defender (player_1, NOT turn_owner_player_id) Catapults, a returnable center skill,
    // and move/influence conversions.
    give_unit(&mut state, 1, "u_catapults", UNIT_CATAPULTS, 3);
    state.players[1].move_points = 1;
    state.players[1].influence_points = 1;
    push_player_modifier(
        &mut state,
        1,
        "mod_m2a",
        ModifierEffect::MoveToAttackConversion {
            attack_type: CombatValueType::Ranged,
            cost_per_point: 1,
        },
        ModifierDuration::Combat,
    );
    state
        .interactive_skill_center
        .push(InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_TOVAK_SHIELD_MASTERY),
            owner_id: PlayerId::from("player_0"),
            placement_turn: 0,
            payload: InteractiveSkillPayload::PrayerOfWeather,
        });

    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: SkillId::from(SKILL_TOVAK_SHIELD_MASTERY),
    };
    let convert_move_action = LegalAction::ConvertMoveToAttack {
        move_points: 1,
        attack_type: CombatValueType::Ranged,
    };
    let def_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(def_legal.actions.contains(&return_action));
    assert!(def_legal.actions.contains(&convert_move_action));
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &return_action, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &convert_move_action, epoch).unwrap();
    assert_eq!(state.players[1].move_points, 0);

    let def_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let catapults_action = def_legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, .. }
                    if unit_instance_id.as_str() == "u_catapults"
            )
        })
        .cloned()
        .expect("Catapults should be activatable by defender");
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &catapults_action, epoch).unwrap();
    assert!(state
        .pvp_combat
        .as_ref()
        .unwrap()
        .current_attack_unit_ids
        .contains(&UnitInstanceId::from("u_catapults")));

    // Commit attack -> pending_attack captures attacking_unit_ids.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ResolveAttack, epoch).unwrap();
    assert_eq!(
        state
            .pvp_combat
            .as_ref()
            .unwrap()
            .pending_attack
            .as_ref()
            .unwrap()
            .attacking_unit_ids,
        vec![UnitInstanceId::from("u_catapults")]
    );

    // Aggressor fully blocks -> switches to Aggressor Attack.
    state.players[0].combat_accumulator.block = 20;
    state.players[0].combat_accumulator.block_elements.cold_fire = 20;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    set_exact_mana(&mut state, 0, &[ManaColor::White]);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();

    // Defender in Block can execute InfluenceToBlock conversion and ApplyBlockBoost.
    push_player_modifier(
        &mut state,
        1,
        "mod_i2b",
        ModifierEffect::InfluenceToBlockConversion {
            element: None,
            cost_per_point: 1,
        },
        ModifierDuration::Combat,
    );
    push_player_modifier(
        &mut state,
        1,
        "mod_boost",
        ModifierEffect::CombatValue {
            value_type: CombatValueType::Block,
            element: None,
            amount: 1,
        },
        ModifierDuration::Combat,
    );
    state.players[1].combat_accumulator.block = 2;
    state.players[1].combat_accumulator.block_elements.physical = 2;
    let convert_inf_action = LegalAction::ConvertInfluenceToBlock {
        influence_points: 1,
        element: None,
    };
    let boost_action = LegalAction::ApplyBlockBoost {
        element: Element::Physical,
    };
    let blk_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(blk_legal.actions.contains(&convert_inf_action));
    assert!(blk_legal.actions.contains(&boost_action));
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &convert_inf_action, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &boost_action, epoch).unwrap();
    assert_eq!(state.players[1].combat_accumulator.block_elements.physical, 4);
}

#[test]
fn partial_defender_restrictions_and_double_pass_draw_cleanup() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(6, false, PvpDefenderAttendance::Partial);
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    state.players[1].pending.stashed_turn_start_pending = Some(Box::new(
        ActivePending::TacticDecision(PendingTacticDecision::ManaSteal),
    ));
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];

    // Partial defender cannot use The Right Moment or non-Motivation skills during RangedSiege.
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(!legal.actions.contains(&LegalAction::ActivateTactic));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_FRENZY
    )));

    // Combat modifier expires on double-pass draw in Melee and stashed pending is restored.
    push_player_modifier(
        &mut state,
        0,
        "mod_combat_dur",
        ModifierEffect::DoublePhysicalAttacks,
        ModifierDuration::Combat,
    );
    for _ in 0..2 {
        let active_idx = if state
            .pvp_combat
            .as_ref()
            .unwrap()
            .current_attacker_id
            .as_ref()
            .map(|p| p.as_str())
            == Some("player_1")
        {
            1
        } else {
            0
        };
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            active_idx,
            &LegalAction::EndCombatPhase,
            epoch,
        )
        .unwrap();
    }
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::Melee
    );

    // Double pass in Melee ends combat as draw.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.pvp_combat.is_none());
    assert!(state
        .active_modifiers
        .iter()
        .all(|m| m.id.as_str() != "mod_combat_dur"));
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
    assert!(!state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));

    // Also verify finish_pvp_combat_draw is safe with Full attendance (sequences CooperativeAssaultEndTurn).
    let (mut state_full, _) = setup_pvp_in_ranged_siege(7, false, PvpDefenderAttendance::Full);
    let draw_events = finish_pvp_combat_draw(&mut state_full);
    assert!(state_full.pvp_combat.is_none());
    assert!(state_full.pending_cooperative_assault_end_turn.is_some());
    assert!(draw_events.iter().any(|e| matches!(
        e,
        GameEvent::PvpCombatEnded {
            outcome: mk_types::enums::PvpCombatOutcome::Draw,
            fame_gained: 0,
            ..
        }
    )));
}

#[test]
fn cross_player_undo_checkpoints_and_empty_hand_melee_pass() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(8, false, PvpDefenderAttendance::Full);

    // Transition to Melee so Aggressor (turn_owner) acts first with reversible cards.
    // Defender's RangedSiege EndCombatPhase must checkpoint undo (prevents cross-player undo).
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());

    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
        epoch,
    )
    .unwrap();
    resolve_any_choice(&mut state, &mut undo, 0, 0);
    assert!(undo.can_undo());
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::Undo));

    // EndCombatPhase in Melee after a reversible card play MUST checkpoint undo.
    {
        let mut melee_pass_state = state.clone();
        let mut melee_pass_undo = undo.clone();
        let epoch = melee_pass_state.action_epoch;
        apply_legal_action(
            &mut melee_pass_state,
            &mut melee_pass_undo,
            0,
            &LegalAction::EndCombatPhase,
            epoch,
        )
        .unwrap();
        assert!(melee_pass_undo.is_checkpoint_active());
        assert!(!melee_pass_undo.can_undo());
    }

    // ResolveAttack immediately checkpoints undo so Defender cannot undo across the handoff.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
    assert!(!enumerate_legal_actions_with_undo(&state, 1, &undo)
        .actions
        .contains(&LegalAction::Undo));

    // Empty hand & deck in Melee offers EndCombatPhase (pass), NOT AnnounceEndOfRound or ForfeitTurn.
    state.players[1].hand.clear();
    state.players[1].deck.clear();
    let def_blk = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(def_blk.actions.contains(&LegalAction::EndCombatPhase));
    assert!(!def_blk.actions.contains(&LegalAction::AnnounceEndOfRound));
    assert!(!def_blk.actions.contains(&LegalAction::ForfeitTurn));
}

#[test]
fn unit_ability_choice_works_in_pvp_attack_and_block_without_softlock() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(9, false, PvpDefenderAttendance::Full);

    // Move to Melee Attack for player_0 and activate Utem Swordsmen ability 2 (AttackOrBlockWoundSelf).
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    give_unit(&mut state, 0, "u_swords_0", UNIT_UTEM_SWORDSMEN, 2);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("u_swords_0"),
            ability_index: 2,
        },
        epoch,
    )
    .unwrap();
    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(choice_legal
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert!(state.players[0].units[0].wounded);

    // Commit attack -> player_1 Block also resolves AttackOrBlockWoundSelf cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    give_unit(&mut state, 1, "u_swords_1", UNIT_UTEM_SWORDSMEN, 2);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("u_swords_1"),
            ability_index: 2,
        },
        epoch,
    )
    .unwrap();
    let blk_choice_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(blk_choice_legal
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].combat_accumulator.block, 6);
    assert!(state.players[1].units[0].wounded);
}

#[test]
fn terrain_based_block_and_sacrifice_execute_in_pvp_combat() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(10, false, PvpDefenderAttendance::Full);
    // Double pass to Melee Attack for player_0.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Offering powered (Sacrifice) at Night with 1 Red + 1 Green crystal grants Siege attack > 0.
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_OFFERING)];
    set_exact_mana(&mut state, 0, &[ManaColor::Red, ManaColor::Black]);
    state.players[0].crystals.red = 1;
    state.players[0].crystals.green = 1;
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_OFFERING),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    resolve_any_choice(&mut state, &mut undo, 0, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 4);
    assert_eq!(
        state.players[0].combat_accumulator.attack.siege_elements.fire,
        4,
        "Sacrifice (Green+Red) must produce Siege Fire 4"
    );
    assert_eq!(
        pvp_eligible_attack_elements(&state, state.pvp_combat.as_ref().unwrap(), 0).total(),
        4
    );
    assert_eq!(state.players[0].crystals.red, 0);
    assert_eq!(state.players[0].crystals.green, 0);
    let mut token_colors: Vec<ManaColor> = state.players[0]
        .pure_mana
        .iter()
        .map(|t| t.color)
        .collect();
    token_colors.sort_by_key(|c| format!("{c:?}"));
    let mut expected_colors = vec![ManaColor::Green, ManaColor::Red];
    expected_colors.sort_by_key(|c| format!("{c:?}"));
    assert_eq!(
        token_colors, expected_colors,
        "Sacrifice must replace the sacrificed crystals with Green and Red mana tokens"
    );

    // Commit attack -> player_1 plays One With The Land powered (TerrainBasedBlock) in Block.
    // Note: uses apply_legal_action matching test_skills_batch3 (pre-existing contains_healing_effect
    // filter in legal_actions/cards.rs excludes Choice cards containing GainHealing in combat).
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    state.players[1].hand = vec![CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)];
    set_exact_mana(&mut state, 1, &[ManaColor::Green]);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    // Without wounds in combat, Move and Heal are filtered out -> TerrainBasedBlock auto-resolves.
    // Plains at Night has move cost 2 and yields Ice Block.
    assert!(state.players[1].pending.active.is_none());
    assert_eq!(
        state.players[1].combat_accumulator.block,
        2,
        "TerrainBasedBlock on Plains at Night must add Ice Block 2"
    );
    assert_eq!(
        state.players[1].combat_accumulator.block_elements.ice,
        2,
        "TerrainBasedBlock at Night must produce Ice Block"
    );
}

#[test]
fn puppet_master_block_full_defender_tactic_coldfire_melee_gate_and_motivation_reject() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(11, false, PvpDefenderAttendance::Full);
    // Full-attendance defender has ROUND_ORDER_TOKEN_FLIPPED, so The Right Moment is blocked.
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));

    // Bare TransformAttacksColdFire (no AddSiegeToAttacks) must NOT enumerate melee-only Rage.
    push_player_modifier(
        &mut state,
        1,
        "mod_coldfire_only",
        ModifierEffect::TransformAttacksColdFire,
        ModifierDuration::Combat,
    );
    state.players[1].hand = vec![CardId::from(CARD_RAGE)];
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(!legal.actions.contains(&LegalAction::ActivateTactic));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } | LegalAction::PlayCardPowered { card_id, .. }
            if card_id.as_str() == CARD_RAGE
    )));

    // Direct apply_use_skill for Motivation must be rejected during RangedSiege.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_MOTIVATION),
        },
        epoch,
    )
    .is_err());

    // Enter Block -> Puppet Master can expend a kept enemy token for Block (armor 4 -> block 2).
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_PUPPET_MASTER));
    state.players[0].kept_enemy_tokens.push(KeptEnemyToken {
        enemy_id: EnemyId::from(ENEMY_PROWLERS),
        token_id: None,
        name: "Prowlers".to_string(),
        attack: 4,
        attack_element: Element::Physical,
        armor: 4,
    });
    state.players[1].combat_accumulator.attack.ranged = 3;
    state.players[1].combat_accumulator.attack.ranged_elements.physical = 3;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ResolveAttack, epoch).unwrap();
    let pm_action = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_PUPPET_MASTER),
    };
    let blk_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(blk_legal.actions.contains(&pm_action));
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &pm_action, epoch).unwrap();
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            mk_types::pending::ChoiceResolution::PuppetMasterUseMode {
                allow_attack,
                allow_block,
                block_value,
                ..
            } => {
                assert!(!*allow_attack);
                assert!(*allow_block);
                assert_eq!(*block_value, 2);
            }
            other => panic!("Expected PuppetMasterUseMode, got {other:?}"),
        },
        other => panic!("Expected ActivePending::Choice, got {other:?}"),
    }
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert!(state.players[0].kept_enemy_tokens.is_empty());
}

#[test]
fn bow_of_starsdawn_allows_ranged_card_in_fortified_pvp_and_filters_non_siege_choice() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(12, true, PvpDefenderAttendance::Full);
    // Defender passes so fortified aggressor attacks in RangedSiege.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();

    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    set_exact_mana(&mut state, 0, &[ManaColor::White]);
    let play_swiftness = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_SWIFTNESS),
        mana_color: Some(BasicManaColor::White),
    };

    // Without BowAttackTransformation, Ranged-only powered Swiftness is hidden while fortified.
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&play_swiftness));

    push_player_modifier(
        &mut state,
        0,
        "mod_bow",
        ModifierEffect::BowAttackTransformation,
        ModifierDuration::Combat,
    );
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&play_swiftness));

    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &play_swiftness, epoch).unwrap();
    // Resolved Ranged choice (index 0) is filtered out while fortified, leaving only Siege (index 1).
    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_indices: Vec<usize> = choice_legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(*choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(
        choice_indices,
        vec![1],
        "only Siege option (index 1) should remain legal"
    );
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 3);
}

#[test]
fn add_siege_to_attacks_enables_melee_unit_abilities_in_pvp_ranged_siege() {
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(13, false, PvpDefenderAttendance::Full);
    // Defender passes so aggressor enters RangedSiege Attack.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();

    give_unit(&mut state, 0, "u_swords_a", UNIT_UTEM_SWORDSMEN, 2);
    give_unit(&mut state, 0, "u_swords_b", UNIT_UTEM_SWORDSMEN, 2);
    let atk_0 = LegalAction::ActivateUnit {
        unit_instance_id: UnitInstanceId::from("u_swords_a"),
        ability_index: 0,
    };
    let atk_2 = LegalAction::ActivateUnit {
        unit_instance_id: UnitInstanceId::from("u_swords_b"),
        ability_index: 2,
    };

    // Without AddSiegeToAttacks, melee unit abilities remain illegal in RangedSiege.
    let legal_before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_before.actions.contains(&atk_0));
    assert!(!legal_before.actions.contains(&atk_2));

    push_player_modifier(
        &mut state,
        0,
        "mod_siege_add",
        ModifierEffect::AddSiegeToAttacks,
        ModifierDuration::Combat,
    );
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_after.actions.contains(&atk_0));
    assert!(legal_after.actions.contains(&atk_2));

    // Execute ability 0 (Attack 3) -> routed into Siege pool (3).
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &atk_0, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);

    // Execute ability 2 (AttackOrBlockWoundSelf 6) -> GainAttack choice -> Siege +6 (total 9).
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &atk_2, epoch).unwrap();
    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(choice_legal
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 9);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert!(state.players[0].units[1].wounded);
}

#[test]
fn attack_with_defeat_bonus_pvp_resolve_attack_clears_stale_tracker() {
    use mk_types::enums::{AttackElement, CombatType};
    use mk_types::pending::{AttackDefeatFameTracker, DeferredPending};

    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(14, false, PvpDefenderAttendance::Full);
    // Defender (player_1) starts RangedSiege Attack.
    state.players[1].hand = vec![CardId::from(CARD_SWIFTNESS)];
    state.players[1].crystals.white = 1;
    let mut trackers = ArrayVec::new();
    trackers.push(AttackDefeatFameTracker {
        source_card_id: Some(CardId::from(mk_data::cards::CARD_CHIVALRY)),
        attack_type: CombatType::Ranged,
        element: AttackElement::Physical,
        amount: 2,
        remaining: 2,
        fame: 0,
        reputation_per_defeat: Some(1),
        fame_per_defeat: Some(1),
        armor_reduction_per_defeat: None,
    });
    state.players[1]
        .pending
        .deferred
        .push(DeferredPending::AttackDefeatFame(trackers));
    state.players[1].reputation = 0;
    state.players[1].fame = 0;

    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &LegalAction::ResolveAttack, epoch).unwrap();

    assert!(
        !state.players[1].pending.deferred.iter().any(|d| {
            matches!(d, DeferredPending::AttackDefeatFame(t) if !t.is_empty())
        }),
        "PvP ResolveAttack must clear stale AttackDefeatFame trackers"
    );
    assert_eq!(state.players[1].reputation, 0);
    assert_eq!(state.players[1].fame, 0);
}

#[test]
fn attack_with_defeat_bonus_pvp_pass_and_finish_clear_trackers() {
    use mk_types::enums::{AttackElement, CombatType};
    use mk_types::pending::{AttackDefeatFameTracker, DeferredPending};

    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(15, false, PvpDefenderAttendance::Full);
    let make_tracker = || {
        let mut trackers = ArrayVec::new();
        trackers.push(AttackDefeatFameTracker {
            source_card_id: Some(CardId::from(mk_data::cards::CARD_CHIVALRY)),
            attack_type: CombatType::Ranged,
            element: AttackElement::Physical,
            amount: 2,
            remaining: 2,
            fame: 0,
            reputation_per_defeat: Some(1),
            fame_per_defeat: Some(1),
            armor_reduction_per_defeat: None,
        });
        DeferredPending::AttackDefeatFame(trackers)
    };

    // Pass without resolving clears the passing attacker's tracker.
    state.players[1].pending.deferred.push(make_tracker());
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(
        !state.players[1].pending.deferred.iter().any(|d| {
            matches!(d, DeferredPending::AttackDefeatFame(t) if !t.is_empty())
        }),
        "PvP pass must clear the passing attacker's AttackDefeatFame tracker"
    );

    // finish_pvp_combat clears trackers for BOTH participants.
    state.players[0].pending.deferred.push(make_tracker());
    state.players[1].pending.deferred.push(make_tracker());
    mk_engine::pvp::finish_pvp_combat(&mut state);
    for idx in [0, 1] {
        assert!(
            !state.players[idx].pending.deferred.iter().any(|d| {
                matches!(d, DeferredPending::AttackDefeatFame(t) if !t.is_empty())
            }),
            "finish_pvp_combat must clear player {idx}'s AttackDefeatFame tracker"
        );
    }
}

#[test]
fn pvp_double_physical_only_doubles_in_melee_phase() {
    let (mut state, _undo) =
        setup_pvp_in_ranged_siege(17, false, PvpDefenderAttendance::Full);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("pvp_sword_double"),
        source: ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_SWORD_OF_JUSTICE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::DoublePhysicalAttacks,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    let atk = &mut state.players[0].combat_accumulator.attack;
    atk.ranged = 3;
    atk.ranged_elements.physical = 3;

    // RangedSiege: physical attack is NOT doubled.
    let pvp_rs = state.pvp_combat.as_deref().unwrap();
    assert_eq!(pvp_eligible_attack_elements(&state, pvp_rs, 0).physical, 3);

    // Melee: physical attack IS doubled (3 -> 6).
    state.pvp_combat.as_deref_mut().unwrap().phase = PvpCombatPhase::Melee;
    let pvp_melee = state.pvp_combat.as_deref().unwrap();
    assert_eq!(pvp_eligible_attack_elements(&state, pvp_melee, 0).physical, 6);
}

#[test]
fn pvp_bow_powered_fortified_unit_delta_and_forked_lightning() {
    use mk_data::skills::SKILL_BRAEVALAR_FORKED_LIGHTNING;
    use mk_data::units::{UNIT_SORCERERS, UNIT_UTEM_CROSSBOWMEN};
    use mk_types::effect::CardEffect;
    use mk_types::enums::CombatType;

    // 1. Fortified PvP RangedSiege: Bow unlocks Utem Crossbowmen Ranged, filters choice to Siege,
    //    and attributes chosen delta to unit_instance_id.
    let (mut state, mut undo) =
        setup_pvp_in_ranged_siege(18, true, PvpDefenderAttendance::Full);
    // Defender acts first in RangedSiege; pass so fortified aggressor attacks.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("pvp_bow_fort"),
        source: ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_BOW_OF_STARSDAWN),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BowAttackTransformation,
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_pvp_xbow"),
        unit_id: UnitId::from(UNIT_UTEM_CROSSBOWMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_pvp_cat"),
        unit_id: UnitId::from(UNIT_CATAPULTS),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Ranged unit ability IS enumerated against fortified defender when Bow is active.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let xbow_act = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 2 }
                    if unit_instance_id.as_str() == "u_pvp_xbow"
            )
        })
        .expect("Utem Crossbowmen Ranged must be enumerated in fortified PvP with Bow Powered")
        .clone();
    apply_checked_action(&mut state, &mut undo, 0, &xbow_act, legal.epoch).unwrap();

    // Only Siege option (index 1 for Ranged input) is legal against fortified PvP defender.
    let choices: Vec<usize> = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(choices, vec![1]);

    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    let xbow_pool = state
        .pvp_combat
        .as_deref()
        .unwrap()
        .current_attack_unit_pools
        .get(&UnitInstanceId::from("u_pvp_xbow"))
        .expect("Bow-resolved unit attack must be attributed to u_pvp_xbow");
    assert_eq!(xbow_pool.siege, 2);
    assert_eq!(xbow_pool.siege_elements.physical, 2);

    // Siege input (Catapults): only Siege option (index 0) is legal.
    let legal_cat = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let cat_act = legal_cat
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 0 }
                    if unit_instance_id.as_str() == "u_pvp_cat"
            )
        })
        .expect("Catapults Siege must be enumerated in fortified PvP")
        .clone();
    apply_checked_action(&mut state, &mut undo, 0, &cat_act, legal_cat.epoch).unwrap();
    let cat_choices: Vec<usize> = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(cat_choices, vec![0]);
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let cat_pool = state
        .pvp_combat
        .as_deref()
        .unwrap()
        .current_attack_unit_pools
        .get(&UnitInstanceId::from("u_pvp_cat"))
        .expect("Bow-resolved Siege unit attack must be attributed to u_pvp_cat");
    assert_eq!(cat_pool.siege, 3);

    // 2. Unfortified PvP: Sorcerers bundled_ranged_attack triggers Bow choice and attributes post-Bow 2x delta.
    let (mut sorc_state, mut sorc_undo) =
        setup_pvp_in_ranged_siege(19, false, PvpDefenderAttendance::Full);
    let epoch = sorc_state.action_epoch;
    apply_legal_action(&mut sorc_state, &mut sorc_undo, 1, &LegalAction::EndCombatPhase, epoch)
        .unwrap();
    let spid = sorc_state.players[0].id.clone();
    sorc_state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("pvp_bow_sorc"),
        source: ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_BOW_OF_STARSDAWN),
            player_id: spid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BowAttackTransformation,
        created_at_round: 1,
        created_by_player_id: spid,
    });
    sorc_state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_pvp_sorc"),
        unit_id: UnitId::from(UNIT_SORCERERS),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    sorc_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    sorc_state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_def_1"),
        unit_id: UnitId::from(UNIT_UTEM_SWORDSMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let legal_sorc = enumerate_legal_actions_with_undo(&sorc_state, 0, &sorc_undo);
    let sorc_act = legal_sorc
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 }
                    if unit_instance_id.as_str() == "u_pvp_sorc"
            )
        })
        .expect("Sorcerers strip-fort bundled ranged ability must be legal in PvP")
        .clone();
    apply_checked_action(&mut sorc_state, &mut sorc_undo, 0, &sorc_act, legal_sorc.epoch).unwrap();
    let epoch = sorc_state.action_epoch;
    apply_checked_action(
        &mut sorc_state,
        &mut sorc_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let sorc_pool = sorc_state
        .pvp_combat
        .as_deref()
        .unwrap()
        .current_attack_unit_pools
        .get(&UnitInstanceId::from("u_pvp_sorc"))
        .expect("Sorcerers bundled_ranged_attack Bow choice must attribute post-Bow delta");
    assert_eq!(sorc_pool.ranged, 6);
    assert_eq!(sorc_pool.ranged_elements.physical, 6);

    // 3. PvP Forked Lightning triggers Bow choice (ColdFire Ranged 1 -> Ranged 2 or Siege 1).
    sorc_state.players[0].skills.push(SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING));
    let legal_fl = enumerate_legal_actions_with_undo(&sorc_state, 0, &sorc_undo);
    let fl_act = legal_fl
        .actions
        .iter()
        .find(|a| {
            matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_FORKED_LIGHTNING)
        })
        .expect("Forked Lightning must be usable in PvP RangedSiege")
        .clone();
    apply_checked_action(&mut sorc_state, &mut sorc_undo, 0, &fl_act, legal_fl.epoch).unwrap();
    match &sorc_state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 2);
            assert!(matches!(
                choice.options[0],
                CardEffect::GainAttackBowResolved {
                    amount: 2,
                    combat_type: CombatType::Ranged,
                    element: Element::ColdFire,
                }
            ));
            assert!(matches!(
                choice.options[1],
                CardEffect::GainAttackBowResolved {
                    amount: 1,
                    combat_type: CombatType::Siege,
                    element: Element::ColdFire,
                }
            ));
        }
        other => panic!("Expected Bow choice for PvP Forked Lightning, got {other:?}"),
    }
}
