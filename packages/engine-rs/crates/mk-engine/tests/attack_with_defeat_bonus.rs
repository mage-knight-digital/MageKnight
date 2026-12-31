//! Integration tests for `DeferredPending::AttackDefeatFame` resolution (#1782):
//! Chivalry (Rep/Fame per defeat) and Explosive Bolt (Armor -1 per defeat).

use std::collections::BTreeMap;

use arrayvec::ArrayVec;
use mk_data::cards::{CARD_CHIVALRY, CARD_EXPLOSIVE_BOLT, CARD_RAGE, CARD_SWIFT_BOLT};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_FIRE_ELEMENTAL, ENEMY_ORC_SKIRMISHERS, ENEMY_PROWLERS, ENEMY_SHADOW,
};
use mk_data::scenarios::{first_reconnaissance_2p, SCENARIO_FIRST_RECONNAISSANCE_2P};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::combat_resolution;
use mk_engine::end_turn::end_turn;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    AttackElement, BasicManaColor, CombatContext, CombatPhase, CombatType, Hero, ManaColor,
    RoundPhase,
};
use mk_types::events::GameEvent;
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, ModifierId, PlayerId, TacticId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{ActivePending, AttackDefeatFameTracker, DeferredPending};
use mk_types::state::{
    CombatEnemy, CombatEnemyOrigin, CombatState, GameState, MagicalSeal, PlayerFlags,
    VOLKARE_COMBAT_INSTANCE_ID,
};

const MOD_BOW: &str = "test_bow_transform";
const MOD_SINGLE_RANGED: &str = "test_single_card_ranged";
const MOD_ADD_SIEGE: &str = "test_add_siege";
const MOD_REMOVE_FIRE_RES: &str = "test_remove_fire_res";

fn make_enemy(instance_id: &str, enemy_id: &str) -> CombatEnemy {
    CombatEnemy {
        instance_id: CombatInstanceId::from(instance_id),
        enemy_id: EnemyId::from(enemy_id),
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest: false,
        summoned_by_instance_id: None,
        is_summoner_hidden: false,
        attacks_blocked: vec![false],
        attacks_damage_assigned: vec![false],
        attacks_cancelled: vec![false],
        origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
    }
}

fn setup_solo_combat(phase: CombatPhase, enemies: Vec<CombatEnemy>) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone()];
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[0].pending.active = None;
    state.players[0].hand.clear();
    state.players[0].play_area.clear();
    state.players[0].discard.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals.red = 3;
    state.players[0].crystals.white = 3;
    state.source.dice.clear();
    state.combat = Some(Box::new(CombatState {
        phase,
        enemies,
        ..CombatState::default()
    }));
    state
}

fn setup_2p_combat(phase: CombatPhase, enemies: Vec<CombatEnemy>) -> GameState {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    for p in &mut state.players {
        p.pending.active = None;
        p.hand.clear();
        p.play_area.clear();
        p.pure_mana.clear();
        p.crystals.red = 3;
        p.crystals.white = 3;
    }
    state.source.dice.clear();
    state.combat = Some(Box::new(CombatState {
        phase,
        enemies,
        ..CombatState::default()
    }));
    state
}

fn apply_action(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Vec<GameEvent> {
    let epoch = state.action_epoch;
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(action),
        "expected {action:?} in legal actions: {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|e| panic!("action {action:?} failed: {e:?}"))
        .events
}

fn play_card(
    state: &mut GameState,
    undo: &mut UndoStack,
    card_id: &str,
    powered: bool,
    mana_color: Option<BasicManaColor>,
) {
    let hand_index = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == card_id)
        .unwrap_or_else(|| panic!("card {card_id} not in hand"));
    let action = if powered {
        LegalAction::PlayCardPowered {
            hand_index,
            card_id: CardId::from(card_id),
            mana_color,
        }
    } else {
        LegalAction::PlayCardBasic {
            hand_index,
            card_id: CardId::from(card_id),
        }
    };
    apply_action(state, undo, 0, &action);
}

fn resolve_choice(state: &mut GameState, undo: &mut UndoStack, choice_index: usize) {
    apply_action(state, undo, 0, &LegalAction::ResolveChoice { choice_index });
}

fn declare_and_resolve_attack(
    state: &mut GameState,
    undo: &mut UndoStack,
    targets: &[&str],
    attack_type: CombatType,
) -> Vec<GameEvent> {
    let combat = state.combat.as_mut().expect("in combat");
    combat.declared_attack_targets =
        Some(targets.iter().map(|&t| CombatInstanceId::from(t)).collect());
    combat.declared_attack_type = Some(attack_type);
    apply_action(state, undo, 0, &LegalAction::ResolveAttack)
}

fn effective_armor(state: &GameState, instance_id: &str) -> u32 {
    let combat = state.combat.as_ref().expect("in combat");
    let enemy = combat
        .enemies
        .iter()
        .find(|e| e.instance_id.as_str() == instance_id)
        .expect("enemy exists");
    let def = combat_resolution::enemy_definition(enemy).expect("enemy def exists");
    let player_id = &state.players[0].id;
    combat_resolution::effective_enemy_armor(
        combat,
        enemy,
        def,
        &state.active_modifiers,
        player_id,
        0,
    )
}

fn has_defeat_trackers(state: &GameState, player_idx: usize) -> bool {
    state.players[player_idx].pending.deferred.iter().any(|d| {
        matches!(d, DeferredPending::AttackDefeatFame(trackers) if !trackers.is_empty())
    })
}

fn add_player_modifier(state: &mut GameState, id: &str, effect: ModifierEffect) {
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_EXPLOSIVE_BOLT),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect,
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
}

fn grant_attack_points(state: &mut GameState, attack_type: CombatType, amount: u32) {
    let acc = &mut state.players[0].combat_accumulator.attack;
    match attack_type {
        CombatType::Melee => {
            acc.normal += amount;
            acc.normal_elements.physical += amount;
        }
        CombatType::Ranged => {
            acc.ranged += amount;
            acc.ranged_elements.physical += amount;
        }
        CombatType::Siege => {
            acc.siege += amount;
            acc.siege_elements.physical += amount;
        }
    }
}

fn select_enemy_index_for(state: &GameState, target_instance_id: &str) -> usize {
    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        }) => eligible_enemy_ids
            .iter()
            .position(|id| id == target_instance_id)
            .unwrap_or_else(|| {
                panic!(
                    "target {target_instance_id} not in eligible_enemy_ids: {eligible_enemy_ids:?}"
                )
            }),
        other => panic!("expected ActivePending::SelectCombatEnemy, got {other:?}"),
    }
}

// =============================================================================
// Test 1: Combined multi-enemy attack + sequential Explosive Bolt prompts + Undo
// =============================================================================

#[test]
fn attack_with_defeat_bonus_explosive_bolt_combined_attack_sequential_prompts_and_undo() {
    let mut state = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("p2", ENEMY_PROWLERS),
            make_enemy("orc", ENEMY_ORC_SKIRMISHERS), // armor 4
            make_enemy("dig", ENEMY_DIGGERS),         // armor 3
        ],
    );
    state.players[0].hand = vec![
        CardId::from(CARD_EXPLOSIVE_BOLT),
        CardId::from(CARD_SWIFT_BOLT),
    ];
    let mut undo = UndoStack::new();

    // Explosive Bolt powered (Ranged 3 + Armor -1/defeat) + Swift Bolt powered (Ranged 4) = Ranged 7.
    play_card(
        &mut state,
        &mut undo,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    play_card(
        &mut state,
        &mut undo,
        CARD_SWIFT_BOLT,
        true,
        Some(BasicManaColor::White),
    );
    assert!(has_defeat_trackers(&state, 0));

    let pre_resolve_snapshot = state.clone();

    declare_and_resolve_attack(&mut state, &mut undo, &["p1", "p2"], CombatType::Ranged);
    assert!(!has_defeat_trackers(&state, 0), "tracker must be drained");

    // 2 defeats => paused on SelectCombatEnemy twice sequentially.
    let orc_idx = select_enemy_index_for(&state, "orc");
    assert_eq!(effective_armor(&state, "orc"), 4);
    assert_eq!(effective_armor(&state, "dig"), 3);

    // Branch A: put -1 on orc, then -1 on dig.
    let branch_a_state = state.clone();
    let branch_a_undo_depth = undo.depth();
    assert!(matches!(
        state.players[0].pending.active.as_ref(),
        Some(ActivePending::SelectCombatEnemy { card_id: Some(cid), .. }) if cid.as_str() == CARD_EXPLOSIVE_BOLT
    ));
    resolve_choice(&mut state, &mut undo, orc_idx);
    assert_eq!(effective_armor(&state, "orc"), 3);
    assert!(matches!(
        state.players[0].pending.active.as_ref(),
        Some(ActivePending::SelectCombatEnemy { card_id: Some(cid), .. }) if cid.as_str() == CARD_EXPLOSIVE_BOLT
    ), "chained SelectCombatEnemy prompt must preserve Explosive Bolt card_id");

    // Undo reverts first SelectCombatEnemy cleanly.
    apply_action(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert_eq!(effective_armor(&state, "orc"), 4);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SelectCombatEnemy { .. })
    ));
    assert_eq!(undo.depth(), branch_a_undo_depth);

    // Re-apply Branch A: -1 on orc, -1 on dig.
    let orc_idx = select_enemy_index_for(&state, "orc");
    resolve_choice(&mut state, &mut undo, orc_idx);
    let dig_idx = select_enemy_index_for(&state, "dig");
    resolve_choice(&mut state, &mut undo, dig_idx);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(effective_armor(&state, "orc"), 3);
    assert_eq!(effective_armor(&state, "dig"), 2);

    // Branch B: stack -2 on dig (3 - 2 = 1).
    let mut state_b = branch_a_state;
    let mut undo_b = UndoStack::new();
    let dig_idx = select_enemy_index_for(&state_b, "dig");
    resolve_choice(&mut state_b, &mut undo_b, dig_idx);
    let dig_idx = select_enemy_index_for(&state_b, "dig");
    resolve_choice(&mut state_b, &mut undo_b, dig_idx);
    assert!(state_b.players[0].pending.active.is_none());
    assert_eq!(effective_armor(&state_b, "dig"), 1);

    // Branch C: clamping at minimum armor 1 even when stacking extra reduction.
    let mut state_c = pre_resolve_snapshot;
    let mut undo_c = UndoStack::new();
    let pid = state_c.players[0].id.clone();
    state_c.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("pre_armor_drop"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_EXPLOSIVE_BOLT),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: "dig".to_string(),
        },
        effect: ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount: -1,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: state_c.round,
        created_by_player_id: pid,
    });
    assert_eq!(effective_armor(&state_c, "dig"), 2);
    declare_and_resolve_attack(&mut state_c, &mut undo_c, &["p1", "p2"], CombatType::Ranged);
    let dig_idx = select_enemy_index_for(&state_c, "dig");
    resolve_choice(&mut state_c, &mut undo_c, dig_idx);
    assert_eq!(effective_armor(&state_c, "dig"), 1);
    let dig_idx = select_enemy_index_for(&state_c, "dig");
    resolve_choice(&mut state_c, &mut undo_c, dig_idx);
    assert_eq!(
        effective_armor(&state_c, "dig"),
        1,
        "Explosive Bolt armor reduction must clamp to minimum 1"
    );
}

// =============================================================================
// Test 2: Immunity filtering (Fire/Arcane/Volkare) & RemoveFireResistance
// =============================================================================

#[test]
fn attack_with_defeat_bonus_explosive_bolt_immunity_and_remove_fire_resistance() {
    let mut volkare = make_enemy(VOLKARE_COMBAT_INSTANCE_ID, "volkare");
    volkare.origin = CombatEnemyOrigin::VolkarePersonal {
        die_color: ManaColor::Red,
    };

    let mut state = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("fire", ENEMY_FIRE_ELEMENTAL),
            make_enemy("shadow", ENEMY_SHADOW),
            volkare,
        ],
    );
    state.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo = UndoStack::new();

    play_card(
        &mut state,
        &mut undo,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    declare_and_resolve_attack(&mut state, &mut undo, &["p1"], CombatType::Ranged);

    assert!(
        state.players[0].pending.active.is_none(),
        "no prompt when all survivors are Fire-resistant, Arcane-Immune, or Volkare"
    );
    assert_eq!(effective_armor(&state, "fire"), 6);
    assert_eq!(effective_armor(&state, "shadow"), 8); // Elusive unblocked armor

    // Strip Fire resistance from Fire Elemental — it becomes eligible and auto-receives -1.
    let mut state2 = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("fire", ENEMY_FIRE_ELEMENTAL),
            make_enemy("shadow", ENEMY_SHADOW),
        ],
    );
    let pid = state2.players[0].id.clone();
    state2.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_REMOVE_FIRE_RES),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_EXPLOSIVE_BOLT),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: "fire".to_string(),
        },
        effect: ModifierEffect::RemoveFireResistance,
        created_at_round: state2.round,
        created_by_player_id: pid,
    });
    state2.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo2 = UndoStack::new();

    play_card(
        &mut state2,
        &mut undo2,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    declare_and_resolve_attack(&mut state2, &mut undo2, &["p1"], CombatType::Ranged);

    assert!(
        state2.players[0].pending.active.is_none(),
        "single eligible Fire Elemental should auto-receive Armor -1 without prompt"
    );
    assert_eq!(effective_armor(&state2, "fire"), 5);
    assert_eq!(effective_armor(&state2, "shadow"), 8); // Elusive unblocked armor
}

// =============================================================================
// Test 3: Second attack in same phase does NOT re-trigger Chivalry
// =============================================================================

#[test]
fn attack_with_defeat_bonus_chivalry_second_attack_does_not_retrigger() {
    let mut state = setup_solo_combat(
        CombatPhase::Attack,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    state.players[0].reputation = 0;
    state.players[0].hand = vec![
        CardId::from(CARD_CHIVALRY),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_RAGE),
    ];
    let mut undo = UndoStack::new();

    // Chivalry basic option 1: Attack 2 + Rep +1 per defeat. Plus Rage (Attack 2) = 4.
    play_card(&mut state, &mut undo, CARD_CHIVALRY, false, None);
    resolve_choice(&mut state, &mut undo, 1);
    play_card(&mut state, &mut undo, CARD_RAGE, false, None);
    resolve_choice(&mut state, &mut undo, 0); // Attack 2
    assert!(has_defeat_trackers(&state, 0));

    declare_and_resolve_attack(&mut state, &mut undo, &["p1"], CombatType::Melee);
    assert_eq!(state.players[0].reputation, 1);
    assert!(!has_defeat_trackers(&state, 0));

    // Second attack in the same Attack phase must NOT re-trigger Chivalry.
    play_card(
        &mut state,
        &mut undo,
        CARD_RAGE,
        true,
        Some(BasicManaColor::Red),
    ); // Attack 4 >= Prowlers armor 3
    declare_and_resolve_attack(&mut state, &mut undo, &["p2"], CombatType::Melee);
    assert_eq!(
        state.players[0].reputation, 1,
        "Chivalry tracker must not re-trigger on a second attack in the same phase"
    );
}

// =============================================================================
// Test 4: Chivalry Reputation clamp (+6 -> +7) & MagicalSeals Fame cap
// =============================================================================

#[test]
fn attack_with_defeat_bonus_chivalry_reputation_clamp_and_seals_fame_cap() {
    // Part A: Reputation clamp at +7
    let mut state = setup_solo_combat(
        CombatPhase::Attack,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    state.players[0].reputation = 6;
    state.players[0].fame = 0;
    state.players[0].hand = vec![CardId::from(CARD_CHIVALRY), CardId::from(CARD_RAGE)];
    let mut undo = UndoStack::new();

    // Chivalry powered option 1 (Attack 4 + Rep +1/defeat, Fame +1/defeat) + Rage basic (Attack 2) = 6.
    play_card(
        &mut state,
        &mut undo,
        CARD_CHIVALRY,
        true,
        Some(BasicManaColor::White),
    );
    resolve_choice(&mut state, &mut undo, 1);
    play_card(&mut state, &mut undo, CARD_RAGE, false, None);
    resolve_choice(&mut state, &mut undo, 0); // Attack 2
    let events = declare_and_resolve_attack(&mut state, &mut undo, &["p1", "p2"], CombatType::Melee);

    assert_eq!(state.players[0].reputation, 7, "reputation must clamp at +7");
    assert_eq!(state.players[0].fame, 6, "2*2 base + 2*1 Chivalry = 6 fame");
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 6);
    let event_fame = events.iter().find_map(|e| match e {
        GameEvent::AttackResolved { fame_gained, .. } => Some(*fame_gained),
        _ => None,
    });
    assert_eq!(event_fame, Some(6));

    // Part B: MagicalSeals Fame cap respected for Chivalry bonus fame and events.
    let mut state_cap = setup_solo_combat(
        CombatPhase::Attack,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    state_cap.players[0].fame = 0;
    // Cap reachable fame at 5 (threshold 6 -> cap 5). Base 4 + bonus 2 = 6 -> capped to 5.
    state_cap.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: 6,
        color: ManaColor::Red,
    }];
    state_cap.players[0].hand = vec![CardId::from(CARD_CHIVALRY), CardId::from(CARD_RAGE)];
    let mut undo_cap = UndoStack::new();

    play_card(
        &mut state_cap,
        &mut undo_cap,
        CARD_CHIVALRY,
        true,
        Some(BasicManaColor::White),
    );
    resolve_choice(&mut state_cap, &mut undo_cap, 1);
    play_card(&mut state_cap, &mut undo_cap, CARD_RAGE, false, None);
    resolve_choice(&mut state_cap, &mut undo_cap, 0); // Attack 2
    let events_cap =
        declare_and_resolve_attack(&mut state_cap, &mut undo_cap, &["p1", "p2"], CombatType::Melee);

    assert_eq!(state_cap.players[0].fame, 5);
    assert_eq!(state_cap.combat.as_ref().unwrap().fame_gained, 5);
    let event_fame_cap = events_cap.iter().find_map(|e| match e {
        GameEvent::AttackResolved { fame_gained, .. } => Some(*fame_gained),
        _ => None,
    });
    assert_eq!(event_fame_cap, Some(5));
}

// =============================================================================
// Test 5: Ghostly Attacks & Cooperative Assault scoping + cleanup
// =============================================================================

#[test]
fn attack_with_defeat_bonus_ghostly_attack_and_cooperative_assault() {
    // Part A: Ghostly Attack suppresses Chivalry Rep/Fame.
    let mut ghostly_chiv =
        setup_solo_combat(CombatPhase::Attack, vec![make_enemy("p1", ENEMY_PROWLERS)]);
    ghostly_chiv.combat.as_mut().unwrap().combat_context = CombatContext::GhostlyAttack;
    ghostly_chiv.players[0].reputation = 0;
    ghostly_chiv.players[0].fame = 0;
    ghostly_chiv.players[0].hand = vec![CardId::from(CARD_CHIVALRY)];
    let mut undo = UndoStack::new();

    play_card(
        &mut ghostly_chiv,
        &mut undo,
        CARD_CHIVALRY,
        true,
        Some(BasicManaColor::White),
    );
    resolve_choice(&mut ghostly_chiv, &mut undo, 1);
    let events =
        declare_and_resolve_attack(&mut ghostly_chiv, &mut undo, &["p1"], CombatType::Melee);
    assert_eq!(ghostly_chiv.players[0].reputation, 0);
    assert_eq!(ghostly_chiv.players[0].fame, 0);
    let event_fame = events.iter().find_map(|e| match e {
        GameEvent::AttackResolved { fame_gained, .. } => Some(*fame_gained),
        _ => None,
    });
    assert_eq!(event_fame, Some(0));

    // Part B: Ghostly Attack still applies Explosive Bolt's Armor -1.
    let mut ghostly_eb = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    ghostly_eb.combat.as_mut().unwrap().combat_context = CombatContext::GhostlyAttack;
    ghostly_eb.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo_eb = UndoStack::new();

    play_card(
        &mut ghostly_eb,
        &mut undo_eb,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    declare_and_resolve_attack(&mut ghostly_eb, &mut undo_eb, &["p1"], CombatType::Ranged);
    assert_eq!(
        effective_armor(&ghostly_eb, "p2"),
        2,
        "Explosive Bolt Armor -1 must still apply in Ghostly Attack"
    );

    // Part C: Cooperative Assault — only targets faced by attacking participant,
    // and end_combat cleans trackers for ALL participants.
    let p0_id = PlayerId::from("player_0");
    let p1_id = PlayerId::from("player_1");
    let mut coop = setup_2p_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("p0_enemy", ENEMY_PROWLERS),
            make_enemy("p1_enemy", ENEMY_PROWLERS),
        ],
    );
    coop.players[0].id = p0_id.clone();
    coop.players[1].id = p1_id.clone();
    coop.turn_order = vec![p0_id.clone(), p1_id.clone()];
    let mut assignments = BTreeMap::new();
    assignments.insert(p0_id.to_string(), vec!["p0_enemy".to_string()]);
    assignments.insert(p1_id.to_string(), vec!["p1_enemy".to_string()]);
    {
        let combat = coop.combat.as_mut().unwrap();
        combat.combat_context = CombatContext::CooperativeAssault;
        combat.enemy_assignments = Some(assignments);
        combat.cooperative_participants = vec![p0_id.clone(), p1_id.clone()];
        combat.active_cooperative_participant_idx = Some(0);
    }
    coop.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo_coop = UndoStack::new();

    play_card(
        &mut coop,
        &mut undo_coop,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    declare_and_resolve_attack(&mut coop, &mut undo_coop, &["p0_enemy"], CombatType::Ranged);
    assert!(coop.players[0].pending.active.is_none());
    assert_eq!(
        effective_armor(&coop, "p1_enemy"),
        3,
        "Explosive Bolt must not target enemies assigned to another coop participant"
    );

    // Put stale trackers on both participants and finish combat via end_combat.
    let mut stale = ArrayVec::new();
    stale.push(AttackDefeatFameTracker {
        source_card_id: Some(CardId::from(CARD_EXPLOSIVE_BOLT)),
        attack_type: CombatType::Ranged,
        element: AttackElement::Physical,
        amount: 3,
        remaining: 3,
        fame: 0,
        reputation_per_defeat: None,
        fame_per_defeat: None,
        armor_reduction_per_defeat: Some(1),
    });
    coop.players[0]
        .pending
        .deferred
        .push(DeferredPending::AttackDefeatFame(stale.clone()));
    coop.players[1]
        .pending
        .deferred
        .push(DeferredPending::AttackDefeatFame(stale));
    coop.combat.as_mut().unwrap().enemies[1].is_defeated = true;
    apply_action(&mut coop, &mut undo_coop, 0, &LegalAction::EndCombatPhase);
    assert!(!has_defeat_trackers(&coop, 0));
    assert!(!has_defeat_trackers(&coop, 1));
}

// =============================================================================
// Test 6: Bow of Starsdawn + Explosive Bolt (choice not swallowed, Siege works)
// =============================================================================

#[test]
fn attack_with_defeat_bonus_bow_of_starsdawn_explosive_bolt() {
    // Branch A: Choose Ranged 6 against unfortified Prowlers.
    let mut state_a = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    add_player_modifier(&mut state_a, MOD_BOW, ModifierEffect::BowAttackTransformation);
    state_a.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo_a = UndoStack::new();

    play_card(
        &mut state_a,
        &mut undo_a,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    assert!(
        matches!(state_a.players[0].pending.active, Some(ActivePending::Choice(_))),
        "Bow of Starsdawn must present Ranged 6 vs Siege 3 choice for Explosive Bolt"
    );
    resolve_choice(&mut state_a, &mut undo_a, 0); // Ranged 6
    assert_eq!(state_a.players[0].combat_accumulator.attack.ranged, 6);
    declare_and_resolve_attack(&mut state_a, &mut undo_a, &["p1"], CombatType::Ranged);
    assert_eq!(effective_armor(&state_a, "p2"), 2);

    // Branch B: Choose Siege 3 against fortified Diggers (siege_only = true).
    let mut state_b = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("dig", ENEMY_DIGGERS), // fortified, armor 3
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    add_player_modifier(&mut state_b, MOD_BOW, ModifierEffect::BowAttackTransformation);
    state_b.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo_b = UndoStack::new();

    play_card(
        &mut state_b,
        &mut undo_b,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    resolve_choice(&mut state_b, &mut undo_b, 1); // Siege 3
    assert_eq!(state_b.players[0].combat_accumulator.attack.siege, 3);
    declare_and_resolve_attack(&mut state_b, &mut undo_b, &["dig"], CombatType::Siege);
    assert_eq!(
        effective_armor(&state_b, "p2"),
        2,
        "Siege 3 chosen via Bow of Starsdawn must still trigger Armor -1 on fortified kill"
    );
}

// =============================================================================
// Test 7: Phase-end, siege_only, Attack-phase pool scoping, turn reset, tracker fields
// =============================================================================

#[test]
fn attack_with_defeat_bonus_phase_end_siege_only_and_tracker_fields() {
    // Part A: Phase-end cleanup (RangedSiege -> Block clears unconsumed tracker).
    let mut state =
        setup_solo_combat(CombatPhase::RangedSiege, vec![make_enemy("p1", ENEMY_PROWLERS)]);
    state.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo = UndoStack::new();

    play_card(
        &mut state,
        &mut undo,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    assert!(has_defeat_trackers(&state, 0));
    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert!(
        !has_defeat_trackers(&state, 0),
        "RangedSiege -> Block must clear unconsumed AttackDefeatFame trackers"
    );

    // Part B: siege_only in RangedSiege drains Ranged tracker WITHOUT awarding bonus.
    let mut state_so = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("dig", ENEMY_DIGGERS), // fortified, armor 3
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    state_so.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo_so = UndoStack::new();

    play_card(
        &mut state_so,
        &mut undo_so,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    grant_attack_points(&mut state_so, CombatType::Siege, 3);
    declare_and_resolve_attack(&mut state_so, &mut undo_so, &["dig"], CombatType::Siege);
    assert!(!has_defeat_trackers(&state_so, 0));
    assert_eq!(
        effective_armor(&state_so, "p2"),
        3,
        "Ranged tracker must NOT trigger on a siege_only fortified attack"
    );

    // Part C: Attack phase pool scoping — Melee attack leaves Ranged tracker intact.
    let mut state_pool = setup_solo_combat(
        CombatPhase::Attack,
        vec![
            make_enemy("p1", ENEMY_PROWLERS),
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    state_pool.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo_pool = UndoStack::new();

    play_card(
        &mut state_pool,
        &mut undo_pool,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    grant_attack_points(&mut state_pool, CombatType::Melee, 3);
    declare_and_resolve_attack(&mut state_pool, &mut undo_pool, &["p1"], CombatType::Melee);
    assert!(
        has_defeat_trackers(&state_pool, 0),
        "unspent Ranged tracker must survive a Melee attack in Attack phase"
    );
    assert_eq!(effective_armor(&state_pool, "p2"), 3);

    // Part D: Turn reset clears stale AttackDefeatFame.
    let mut state_reset = setup_solo_combat(CombatPhase::Attack, vec![]);
    state_reset.combat = None;
    state_reset.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let mut trackers = ArrayVec::new();
    trackers.push(AttackDefeatFameTracker {
        source_card_id: Some(CardId::from(CARD_CHIVALRY)),
        attack_type: CombatType::Melee,
        element: AttackElement::Physical,
        amount: 2,
        remaining: 2,
        fame: 0,
        reputation_per_defeat: Some(1),
        fame_per_defeat: None,
        armor_reduction_per_defeat: None,
    });
    state_reset.players[0]
        .pending
        .deferred
        .push(DeferredPending::AttackDefeatFame(trackers));
    end_turn(&mut state_reset, 0).expect("end_turn should succeed");
    assert!(!has_defeat_trackers(&state_reset, 0));

    // Part E: source_card_id, element, SingleCardRanged propagated into tracker.
    let mut state_meta =
        setup_solo_combat(CombatPhase::Attack, vec![make_enemy("p1", ENEMY_PROWLERS)]);
    add_player_modifier(
        &mut state_meta,
        MOD_SINGLE_RANGED,
        ModifierEffect::SingleCardRanged,
    );
    state_meta.players[0].hand = vec![CardId::from(CARD_CHIVALRY)];
    let mut undo_meta = UndoStack::new();
    play_card(&mut state_meta, &mut undo_meta, CARD_CHIVALRY, false, None);
    resolve_choice(&mut state_meta, &mut undo_meta, 1);
    let tracker = state_meta.players[0]
        .pending
        .deferred
        .iter()
        .find_map(|d| match d {
            DeferredPending::AttackDefeatFame(t) => t.first(),
            _ => None,
        })
        .expect("tracker registered");
    assert_eq!(
        tracker.source_card_id.as_ref().map(CardId::as_str),
        Some(CARD_CHIVALRY)
    );
    assert_eq!(tracker.attack_type, CombatType::Ranged);
    assert_eq!(tracker.element, AttackElement::Physical);

    // Part F: AddSiegeToAttacks mirrors Chivalry Melee into Siege in RangedSiege (including fortified).
    let mut state_siege =
        setup_solo_combat(CombatPhase::RangedSiege, vec![make_enemy("dig", ENEMY_DIGGERS)]);
    add_player_modifier(
        &mut state_siege,
        MOD_ADD_SIEGE,
        ModifierEffect::AddSiegeToAttacks,
    );
    state_siege.players[0].reputation = 0;
    state_siege.players[0].hand = vec![CardId::from(CARD_CHIVALRY), CardId::from(CARD_RAGE)];
    let mut undo_siege = UndoStack::new();
    play_card(&mut state_siege, &mut undo_siege, CARD_CHIVALRY, false, None);
    resolve_choice(&mut state_siege, &mut undo_siege, 1); // Attack 2 + Rep +1/defeat
    play_card(&mut state_siege, &mut undo_siege, CARD_RAGE, false, None); // Attack 2 -> total 4 Siege
    resolve_choice(&mut state_siege, &mut undo_siege, 0); // Attack 2
    declare_and_resolve_attack(&mut state_siege, &mut undo_siege, &["dig"], CombatType::Siege);
    assert_eq!(
        state_siege.players[0].reputation, 1,
        "AddSiegeToAttacks-mirrored Chivalry Melee must award Rep +1 on Siege kill"
    );
    assert!(!has_defeat_trackers(&state_siege, 0));

    // Part G: Failed ResolveAttack (invoked directly bypassing legal sufficiency gate)
    // still drains matching trackers without awarding bonuses.
    let mut state_fail = setup_solo_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy("orc", ENEMY_ORC_SKIRMISHERS), // armor 4 > Explosive Bolt 3
            make_enemy("p2", ENEMY_PROWLERS),
        ],
    );
    state_fail.players[0].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    let mut undo_fail = UndoStack::new();
    play_card(
        &mut state_fail,
        &mut undo_fail,
        CARD_EXPLOSIVE_BOLT,
        true,
        Some(BasicManaColor::Red),
    );
    assert!(has_defeat_trackers(&state_fail, 0));
    {
        let combat = state_fail.combat.as_mut().unwrap();
        combat.declared_attack_targets = Some(vec![CombatInstanceId::from("orc")]);
        combat.declared_attack_type = Some(CombatType::Ranged);
    }
    let epoch = state_fail.action_epoch;
    let events = apply_legal_action(
        &mut state_fail,
        &mut undo_fail,
        0,
        &LegalAction::ResolveAttack,
        epoch,
    )
    .expect("direct ResolveAttack should succeed with defeated=false")
    .events;
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::AttackResolved { defeated: false, .. }
    )));
    assert!(
        !has_defeat_trackers(&state_fail, 0),
        "failed ResolveAttack must still drain matching trackers"
    );
    assert_eq!(effective_armor(&state_fail, "p2"), 3);
}
