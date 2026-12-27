use mk_data::cards::{CARD_BANNER_OF_GLORY, CARD_MARCH, CARD_RAGE, CARD_WOUND};
use mk_data::enemies::{ENEMY_MUMMY, ENEMY_SWAMP_DRAGON};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::levels::LEVEL_THRESHOLDS;
use mk_data::scenarios::{
    first_reconnaissance_2p, first_reconnaissance_3p, SCENARIO_FIRST_RECONNAISSANCE_2P,
    SCENARIO_FIRST_RECONNAISSANCE_3P,
};
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_FIRE_MAGIC, SKILL_TOVAK_NIGHT_SHARPSHOOTING, SKILL_WOLFHAWK_DUELING,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_THE_RIGHT_MOMENT};
use mk_data::units::UNIT_PEASANTS;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::process_level_ups_pub;
use mk_engine::ghostly_attacks::evaluate_trigger_for_level;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{CombatContext, CombatPhase, EnemyColor, Hero, ManaColor, RoundPhase};
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, ModifierId, SkillId, SourceDieId, TacticId,
    UnitId, UnitInstanceId,
};
use mk_types::legal_action::{GhostlyAttackDecision, LegalAction};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{ActivePending, PendingGhostlyAttackChoice};
use mk_types::state::{
    BannerAttachment, CombatEnemy, CombatEnemyOrigin, CompetitiveVariantsConfig, GameState,
    GhostlyAttackPhase, GhostlyAttackTrigger, PlayerFlags, PlayerUnit, SourceDie,
};

fn setup_2p_ghostly(seed: u32) -> GameState {
    let mut cfg = first_reconnaissance_2p();
    cfg.variants = CompetitiveVariantsConfig {
        ghostly_attacks: true,
        ..Default::default()
    };
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Tovak, Hero::Arythea],
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state
}

fn setup_3p_ghostly(seed: u32) -> GameState {
    let mut cfg = first_reconnaissance_3p();
    cfg.variants = CompetitiveVariantsConfig {
        ghostly_attacks: true,
        ..Default::default()
    };
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Tovak, Hero::Arythea, Hero::Norowas],
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    place_initial_tiles(&mut state);
    state
}

fn enter_player_turns(state: &mut GameState) {
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    if state.players.len() > 2 {
        state.players[2].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    }
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    for player in &mut state.players {
        player.pending.active = None;
    }
}

fn apply_action(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: LegalAction,
) {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(&action),
        "expected {action:?} in legal actions: {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, player_idx, &action, legal.epoch)
        .unwrap_or_else(|e| panic!("action {action:?} failed: {e:?}"));
}

fn make_enemy(
    instance_id: &str,
    enemy_id: &str,
    origin: CombatEnemyOrigin,
    summoned_by: Option<&str>,
) -> CombatEnemy {
    CombatEnemy {
        instance_id: CombatInstanceId::from(instance_id),
        enemy_id: EnemyId::from(enemy_id),
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest: false,
        summoned_by_instance_id: summoned_by.map(CombatInstanceId::from),
        is_summoner_hidden: false,
        attacks_blocked: vec![false],
        attacks_damage_assigned: vec![false],
        attacks_cancelled: vec![false],
        origin,
    }
}

#[test]
fn ghostly_disabled_zero_rng_impact() {
    let cfg = first_reconnaissance_2p();
    let baseline = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Arythea],
        cfg.clone(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    assert!(baseline.ghostly_attacks.is_none());
    assert!(baseline.pending_ghostly_attack.is_none());
    assert!(to_client_state(&baseline, &baseline.players[0].id)
        .ghostly_attacks
        .is_none());

    let mut cfg_explicit = cfg;
    cfg_explicit.variants = CompetitiveVariantsConfig::default();
    let explicit = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Arythea],
        cfg_explicit,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    assert_eq!(baseline.rng, explicit.rng);
    assert_eq!(baseline.source.dice.len(), explicit.source.dice.len());
}

#[test]
fn ghostly_level_distance_and_special_cases() {
    let mut state_2p = setup_2p_ghostly(7);
    // First level up (1 -> 2): never attacked.
    state_2p.players[1].level = 1;
    assert_eq!(evaluate_trigger_for_level(&state_2p, 0, 2), None);
    // Second level up (2 -> 3) in 2P: Brown (d_all = 2).
    assert_eq!(
        evaluate_trigger_for_level(&state_2p, 0, 3),
        Some(GhostlyAttackTrigger::Brown)
    );
    // d_all = 3 -> Red.
    assert_eq!(
        evaluate_trigger_for_level(&state_2p, 0, 4),
        Some(GhostlyAttackTrigger::Red)
    );
    // d_all >= 4 -> Both.
    assert_eq!(
        evaluate_trigger_for_level(&state_2p, 0, 5),
        Some(GhostlyAttackTrigger::Both)
    );
    assert_eq!(
        evaluate_trigger_for_level(&state_2p, 0, 7),
        Some(GhostlyAttackTrigger::Both)
    );

    let mut state_3p = setup_3p_ghostly(9);
    // [4, 3, 1]: d_all = 1, d_last = 3 -> Brown.
    state_3p.players[1].level = 3;
    state_3p.players[2].level = 1;
    assert_eq!(
        evaluate_trigger_for_level(&state_3p, 0, 4),
        Some(GhostlyAttackTrigger::Brown)
    );
    // [4, 2, 2]: d_all = 2, d_last = 2 -> Brown.
    state_3p.players[1].level = 2;
    state_3p.players[2].level = 2;
    assert_eq!(
        evaluate_trigger_for_level(&state_3p, 0, 4),
        Some(GhostlyAttackTrigger::Brown)
    );
    // [3, 2, 1]: d_all = 1, d_last = 2 -> safe.
    state_3p.players[1].level = 2;
    state_3p.players[2].level = 1;
    assert_eq!(evaluate_trigger_for_level(&state_3p, 0, 3), None);
    // [5, 2, 2]: d_all = 3, d_last = 3 -> highest is Red.
    state_3p.players[1].level = 2;
    state_3p.players[2].level = 2;
    assert_eq!(
        evaluate_trigger_for_level(&state_3p, 0, 5),
        Some(GhostlyAttackTrigger::Red)
    );
}

#[test]
fn ghostly_reveal_replenish_and_no_attack_phase_no_rewards() {
    let mut state = setup_2p_ghostly(11);
    enter_player_turns(&mut state);
    let mut undo = UndoStack::new();

    // Face-down tokens stay hidden in ClientGameState before EOT reveal.
    let initial_ga = state.ghostly_attacks.clone().unwrap();
    let initial_brown = initial_ga.brown_token.clone().expect("brown token drawn");
    let initial_red = initial_ga.red_token.clone().expect("red token drawn");
    let client_before = to_client_state(&state, &state.players[0].id);
    let client_ga = client_before.ghostly_attacks.expect("ghostly state projected");
    assert!(client_ga.has_brown_token);
    assert!(client_ga.has_red_token);
    assert!(client_ga.queued_attacks.is_empty());

    // Start P0 at level 2 (no pending skill draw on 2 -> 3 odd level-up).
    state.players[0].level = 2;
    state.players[0].fame = LEVEL_THRESHOLDS[2] as i32; // level 3
    let snapshot_before_lvl = state.clone();
    process_level_ups_pub(&mut state, 0);
    assert_eq!(state.players[0].level, 3);
    assert_eq!(
        state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .pending_turn_triggers
            .get(&0)
            .copied(),
        Some(GhostlyAttackTrigger::Brown)
    );
    assert!(state.ghostly_attacks.as_ref().unwrap().queued_attacks.is_empty());
    assert_eq!(
        state.ghostly_attacks.as_ref().unwrap().brown_token,
        Some(initial_brown.clone())
    );
    assert_eq!(
        state.rng, snapshot_before_lvl.rng,
        "mid-turn odd-level trigger must not consume RNG before EOT reveal"
    );

    // Clear level-up pending rewards so EOT completes cleanly.
    state.players[0].pending.active = None;
    state.players[0].pending.deferred.clear();
    // Ensure P0/P1 have cards to avoid ending the round.
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 5];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    // End P0's turn -> reveals initial_brown, immediately replenishes Fame track brown_token.
    apply_action(&mut state, &mut undo, 0, LegalAction::EndTurn);
    let ga_after_p0 = state.ghostly_attacks.as_ref().unwrap();
    assert_eq!(
        ga_after_p0.queued_attacks.get(&0).cloned(),
        Some(vec![initial_brown.clone()])
    );
    assert!(ga_after_p0.pending_turn_triggers.is_empty());
    let replenished_brown = ga_after_p0.brown_token.clone().expect("brown token replenished");
    assert_ne!(replenished_brown, initial_brown);
    assert_eq!(ga_after_p0.red_token, Some(initial_red));

    // Client now sees the revealed queued attack.
    let client_after_reveal = to_client_state(&state, &state.players[1].id);
    assert_eq!(
        client_after_reveal
            .ghostly_attacks
            .unwrap()
            .queued_attacks[0]
            .token_ids,
        vec![initial_brown.clone()]
    );

    // End P1's turn -> intercepts P0 with ActivePending::GhostlyAttack before P0's next turn.
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_action(&mut state, &mut undo, 1, LegalAction::EndTurn);
    assert_eq!(state.current_player_index, 0);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::GhostlyAttack(PendingGhostlyAttackChoice {
            token_already_flipped: false,
            ..
        }))
    ));

    // Enter LimitedCombat and install a deterministic surviving brown enemy + summoned token
    // plus Bow/Dueling/Glory modifiers.
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::LimitedCombat,
        },
    );
    {
        let combat = state.combat.as_deref().expect("combat active");
        assert_eq!(combat.combat_context, CombatContext::GhostlyAttack);
        assert!(combat.units_allowed);
        assert!(!combat.night_mana_rules);
        assert!(!combat.is_at_fortified_site);
    }
    assert!(to_client_state(&state, &state.players[0].id)
        .combat
        .unwrap()
        .is_ghostly_attack);
    let combat = state.combat.as_deref_mut().expect("combat active");

    let mummy_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MUMMY, 901));
    let dragon_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_SWAMP_DRAGON, 902));
    combat.enemies = vec![
        make_enemy(
            "enemy_0",
            ENEMY_MUMMY,
            CombatEnemyOrigin::EncounterOnly {
                token_id: Some(mummy_tok.clone()),
            },
            None,
        ),
        make_enemy(
            "enemy_1",
            ENEMY_SWAMP_DRAGON,
            CombatEnemyOrigin::Summoned {
                token_id: dragon_tok.clone(),
                color: EnemyColor::Red,
            },
            Some("enemy_0"),
        ),
    ];
    combat.ranged_siege_defeats = 1;
    let p0_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("bow_mod"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BowPhaseFameTracking { fame_per_enemy: 2 },
        created_at_round: state.round,
        created_by_player_id: p0_id.clone(),
    });
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("duel_mod"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::DuelingTarget {
            enemy_instance_id: "enemy_0".to_string(),
            attack_applied: false,
            unit_involved: false,
        },
        created_at_round: state.round,
        created_by_player_id: p0_id.clone(),
    });
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u0"),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: mk_types::enums::UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: UnitInstanceId::from("u0"),
        is_used_this_round: false,
    });

    let fame_before = state.players[0].fame;
    let rep_before = state.players[0].reputation;
    let brown_discard_before = state.enemy_tokens.brown_discard.len();
    let red_discard_before = state.enemy_tokens.red_discard.len();

    // RangedSiege -> Block (BowPhaseFameTracking suppressed!).
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(state.players[0].fame, fame_before);

    // Block -> AssignDamage (skip blocking).
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);

    // Assign unblocked damage to hero (unit u0 is ready so player must choose).
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
    );

    // Ending AssignDamage MUST skip Attack phase, be irreversible (checkpoint), award 0 Fame/rep,
    // and return both ghostly + summoned tokens to their discard piles.
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    assert!(state.combat.is_none(), "no Attack phase after Ghostly AssignDamage");
    assert!(state.pending_ghostly_attack.is_none());
    assert!(!undo.can_undo(), "AssignDamage exit in GhostlyAttack must be Checkpoint");
    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].reputation, rep_before);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 0);
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    assert_eq!(state.enemy_tokens.brown_discard.len(), brown_discard_before + 1);
    assert_eq!(state.enemy_tokens.red_discard.len(), red_discard_before + 1);
    assert!(state.players[0].hand.contains(&CardId::from(CARD_WOUND)));
}

#[test]
fn ghostly_full_turn_vs_limited_combat() {
    let mut state = setup_2p_ghostly(17);
    enter_player_turns(&mut state);
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from("d0"),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    state.players[0].skills = vec![
        SkillId::from(SKILL_TOVAK_NIGHT_SHARPSHOOTING), // OncePerTurn (combat)
        SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC),   // OncePerRound (any phase)
    ];
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 4];
    let tok = state.ghostly_attacks.as_mut().unwrap().brown_token.take().unwrap();
    state
        .ghostly_attacks
        .as_mut()
        .unwrap()
        .queued_attacks
        .insert(0, vec![tok]);
    state.current_player_index = 1;
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    // Advance from P1 -> triggers Ghostly Attack before P0's turn slot.
    let mut undo_setup = UndoStack::new();
    apply_action(&mut state, &mut undo_setup, 1, LegalAction::EndTurn);
    assert_eq!(state.current_player_index, 0);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::GhostlyAttack(_))
    ));

    // Limited Combat gating.
    let mut limited = state.clone();
    let mut undo = UndoStack::new();
    apply_action(
        &mut limited,
        &mut undo,
        0,
        LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::LimitedCombat,
        },
    );
    assert!(limited.players[0]
        .flags
        .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT));
    let legal = enumerate_legal_actions_with_undo(&limited, 0, &undo);
    // OncePerTurn skill is blocked, OncePerRound remains usable, extra-turn tactic & base Source die forbidden.
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id, .. } if skill_id.as_str() == SKILL_TOVAK_NIGHT_SHARPSHOOTING
    )));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id, .. } if skill_id.as_str() == SKILL_ARYTHEA_DARK_FIRE_MAGIC
    )));
    assert!(!legal.actions.contains(&LegalAction::ActivateTactic));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered {
            mana_color: Some(mk_types::enums::BasicManaColor::Red),
            ..
        }
    )));

    // Finish combat -> cleans up without drawing and enters regular turn.
    apply_action(&mut limited, &mut undo, 0, LegalAction::EndCombatPhase);
    apply_action(&mut limited, &mut undo, 0, LegalAction::EndCombatPhase);
    apply_action(&mut limited, &mut undo, 0, LegalAction::EndCombatPhase);
    assert!(limited.combat.is_none());
    assert!(!limited.players[0]
        .flags
        .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT));
    assert_eq!(limited.current_player_index, 0);
    assert_eq!(limited.players[0].deck.len(), 4, "Limited Combat must not draw");

    // Full Turn with emptied hand + deck MUST allow EndTurn (not forced ForfeitTurn).
    let mut full = state;
    let mut undo_full = UndoStack::new();
    full.players[0].hand.clear();
    full.players[0].deck.clear();
    apply_action(
        &mut full,
        &mut undo_full,
        0,
        LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::FullTurn,
        },
    );
    assert!(!full.players[0]
        .flags
        .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT));
    assert_eq!(
        full.pending_ghostly_attack.as_ref().unwrap().phase,
        GhostlyAttackPhase::InFullTurn
    );
    // In FullTurn, both OncePerTurn and OncePerRound skills are allowed.
    let full_combat_legal = enumerate_legal_actions_with_undo(&full, 0, &undo_full);
    assert!(full_combat_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id, .. } if skill_id.as_str() == SKILL_TOVAK_NIGHT_SHARPSHOOTING
    )));
    assert!(full_combat_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id, .. } if skill_id.as_str() == SKILL_ARYTHEA_DARK_FIRE_MAGIC
    )));
    apply_action(&mut full, &mut undo_full, 0, LegalAction::EndCombatPhase);
    apply_action(&mut full, &mut undo_full, 0, LegalAction::EndCombatPhase);
    apply_action(&mut full, &mut undo_full, 0, LegalAction::EndCombatPhase);
    let post_legal = enumerate_legal_actions_with_undo(&full, 0, &undo_full);
    assert!(!post_legal.actions.contains(&LegalAction::ForfeitTurn));
    assert!(post_legal.actions.contains(&LegalAction::EndTurn));
}

#[test]
fn ghostly_flipped_token_forces_limited_combat_then_skips_turn() {
    let mut state = setup_2p_ghostly(23);
    enter_player_turns(&mut state);
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 4];
    let tok = state.ghostly_attacks.as_mut().unwrap().brown_token.take().unwrap();
    state
        .ghostly_attacks
        .as_mut()
        .unwrap()
        .queued_attacks
        .insert(0, vec![tok]);
    // P0's Round Order token was flipped before their next turn (e.g. Cooperative City Assault).
    state.players[0]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    state.current_player_index = 1;
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 1, LegalAction::EndTurn);

    // P0 MUST be intercepted BEFORE flipped-token skip with only LimitedCombat legal.
    assert_eq!(state.current_player_index, 0);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::ResolveGhostlyAttack {
        decision: GhostlyAttackDecision::LimitedCombat,
    }));
    assert!(!legal.actions.contains(&LegalAction::ResolveGhostlyAttack {
        decision: GhostlyAttackDecision::FullTurn,
    }));
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::FullTurn,
        },
        legal.epoch,
    )
    .is_err());

    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::LimitedCombat,
        },
    );
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);

    // After Limited Combat finishes, P0's flipped regular turn is skipped -> P1 is active.
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert_eq!(state.current_player_index, 1);
    assert_eq!(state.players[0].deck.len(), 4);
}

#[test]
fn ghostly_cross_round_attack_triggers_before_round2_turn1() {
    let mut state = setup_2p_ghostly(31);
    enter_player_turns(&mut state);
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[1].hand.clear();
    state.players[1].deck.clear();
    // P0 reaches level 3 (d_all = 2 -> Brown) at end of Round 1.
    state.players[0].fame = LEVEL_THRESHOLDS[2] as i32;
    process_level_ups_pub(&mut state, 0);
    state.players[0].pending.active = None;
    state.players[0].pending.deferred.clear();

    let initial_brown = state
        .ghostly_attacks
        .as_ref()
        .unwrap()
        .brown_token
        .clone()
        .unwrap();

    // P0 finishes Round 1 -> announces End of Round, then forfeits turn to reveal initial_brown.
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 0, LegalAction::AnnounceEndOfRound);
    apply_action(&mut state, &mut undo, 0, LegalAction::ForfeitTurn);
    assert_eq!(
        state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .queued_attacks
            .get(&0)
            .cloned(),
        Some(vec![initial_brown.clone()])
    );

    // P1 finishes Round 1 -> ends round -> Round 2 TacticsSelection.
    apply_action(&mut state, &mut undo, 1, LegalAction::ForfeitTurn);
    assert_eq!(state.round, 2);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    let ga = state.ghostly_attacks.as_ref().unwrap();
    assert!(ga.pending_turn_triggers.is_empty());
    assert_eq!(ga.queued_attacks.get(&0).cloned(), Some(vec![initial_brown]));

    // Pick tactics so P0 goes first in Round 2 (lowest tactic for player_0, highest for player_1).
    for _ in 0..2 {
        let selector_id = state.current_tactic_selector.clone().unwrap();
        let selector_idx = state.players.iter().position(|p| p.id == selector_id).unwrap();
        let tactic_id = if selector_idx == 0 {
            state.available_tactics.first().cloned().unwrap()
        } else {
            state.available_tactics.last().cloned().unwrap()
        };
        apply_action(
            &mut state,
            &mut undo,
            selector_idx,
            LegalAction::SelectTactic { tactic_id },
        );
    }
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    let first_actor = state.turn_order[state.current_player_index as usize].clone();
    let first_idx = state.players.iter().position(|p| p.id == first_actor).unwrap();
    assert_eq!(first_idx, 0);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::GhostlyAttack(PendingGhostlyAttackChoice {
            token_already_flipped: false,
            ..
        }))
    ));
}

#[test]
fn ghostly_extra_turn_triggers_and_stashes_tactic_pending() {
    let mut state = setup_2p_ghostly(37);
    enter_player_turns(&mut state);
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[0].fame = LEVEL_THRESHOLDS[2] as i32;
    process_level_ups_pub(&mut state, 0);
    state.players[0].pending.active = None;
    state.players[0].pending.deferred.clear();
    state.players[0].tactic_state.extra_turn_pending = true;
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 0, LegalAction::EndTurn);

    // Extra turn stays on P0 AND immediately triggers the queued Ghostly Attack.
    assert_eq!(state.current_player_index, 0);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::GhostlyAttack(_))
    ));
    assert!(state.pending_ghostly_attack.as_ref().unwrap().turn_slot_initialized);
}

#[test]
fn ghostly_suppresses_chalice_wound_discard_and_banner_glory_tracking() {
    let mut state = setup_2p_ghostly(41);
    enter_player_turns(&mut state);
    let p0_id = state.players[0].id.clone();
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_BANNER_OF_GLORY)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u0"),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: mk_types::enums::UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let tok = state
        .ghostly_attacks
        .as_mut()
        .unwrap()
        .brown_token
        .take()
        .unwrap();
    state
        .ghostly_attacks
        .as_mut()
        .unwrap()
        .queued_attacks
        .insert(0, vec![tok]);
    state.current_player_index = 1;
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 1, LegalAction::EndTurn);
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::FullTurn,
        },
    );

    // Activate unit u0 to block in Ghostly Combat, mark enemy defeated, and attach VampiricChalicePending.
    let mummy_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MUMMY, 999));
    let mut defeated = make_enemy(
        "enemy_0",
        ENEMY_MUMMY,
        CombatEnemyOrigin::EncounterOnly {
            token_id: Some(mummy_tok),
        },
        None,
    );
    defeated.is_defeated = true;
    state.combat.as_deref_mut().unwrap().enemies = vec![defeated];
    // Simulate a unit attack/block recorded during Ghostly Attack.
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("chalice_mod"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::VampiricChalicePending,
        created_at_round: state.round,
        created_by_player_id: p0_id,
    });

    // Advance to Block phase where Peasants can activate its Block ability during GhostlyAttack.
    state.combat.as_deref_mut().unwrap().enemies[0].is_defeated = false;
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("u0"),
            ability_index: 1,
        },
    );
    assert!(
        state.players[0]
            .units_attacked_or_blocked_this_turn
            .is_empty(),
        "GhostlyAttack must not record unit for retroactive Banner of Glory Fame"
    );

    // Defeat enemy and end Ghostly Attack via Block early collapse.
    state.combat.as_deref_mut().unwrap().enemies[0].is_defeated = true;
    apply_action(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    assert!(state.combat.is_none());
    assert_eq!(
        state.completed_combat.as_ref().unwrap().enemies_defeated,
        0,
        "GhostlyAttack must report 0 enemies_defeated to Vampiric Chalice"
    );
    assert!(
        state.players[0].hand.contains(&CardId::from(CARD_WOUND)),
        "VampiricChalicePending must not discard wounds on GhostlyAttack defeats"
    );
}

#[test]
fn ghostly_round_start_and_extra_turn_preserve_glade_mana() {
    use mk_data::tactics::TACTIC_PLANNING;
    use mk_types::enums::{SiteType, Terrain, TileId, TimeOfDay};
    use mk_types::hex::HexCoord;
    use mk_types::modifier::RuleOverride;
    use mk_types::state::{HexState, Site};

    const GLADE_COORD: HexCoord = HexCoord::new(0, 0);

    let place_glade = |state: &mut GameState| {
        state.time_of_day = TimeOfDay::Day;
        state.players[0].position = Some(GLADE_COORD);
        state.map.hexes.insert(
            GLADE_COORD.key(),
            HexState {
                coord: GLADE_COORD,
                terrain: Terrain::Forest,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type: SiteType::MagicalGlade,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    mine_color: None,
                    deep_mine_colors: None,
                    city_color: None,
                }),
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    };

    let queue_brown = |state: &mut GameState| {
        let tok = state
            .ghostly_attacks
            .as_mut()
            .unwrap()
            .brown_token
            .take()
            .unwrap();
        state
            .ghostly_attacks
            .as_mut()
            .unwrap()
            .queued_attacks
            .insert(0, vec![tok]);
    };

    let finish_limited_combat = |state: &mut GameState, undo: &mut UndoStack| {
        apply_action(
            state,
            undo,
            0,
            LegalAction::ResolveGhostlyAttack {
                decision: GhostlyAttackDecision::LimitedCombat,
            },
        );
        // Must NOT have received glade mana during pre-turn LimitedCombat.
        assert!(
            state.players[0].pure_mana.is_empty(),
            "glade mana must not be granted before pre-turn LimitedCombat"
        );
        apply_action(state, undo, 0, LegalAction::EndCombatPhase); // RangedSiege -> Block
        apply_action(state, undo, 0, LegalAction::EndCombatPhase); // Block -> AssignDamage
        apply_action(state, undo, 0, LegalAction::EndCombatPhase); // AssignDamage -> end combat
    };

    // 1. Round-start (TacticsSelection -> PlayerTurns) + LimitedCombat.
    let mut state = setup_2p_ghostly(61);
    place_glade(&mut state);
    queue_brown(&mut state);
    state.round_phase = RoundPhase::TacticsSelection;
    state.available_tactics = vec![
        TacticId::from(TACTIC_EARLY_BIRD),
        TacticId::from(TACTIC_PLANNING),
    ];
    state.players[0].selected_tactic = None;
    state.players[1].selected_tactic = None;
    state.tactics_selection_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_tactic_selector = Some(state.players[0].id.clone());
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        1,
        LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_PLANNING),
        },
    );
    assert!(
        state.players[0].pure_mana.is_empty(),
        "round-start glade mana must be deferred until after GhostlyAttack prompt"
    );
    finish_limited_combat(&mut state, &mut undo);
    assert_eq!(
        state.players[0].pure_mana.len(),
        1,
        "round-start glade mana must be granted for regular turn after LimitedCombat"
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Gold);

    // 2. Round-start + FullTurn.
    let mut state = setup_2p_ghostly(62);
    place_glade(&mut state);
    queue_brown(&mut state);
    state.round_phase = RoundPhase::TacticsSelection;
    state.available_tactics = vec![
        TacticId::from(TACTIC_EARLY_BIRD),
        TacticId::from(TACTIC_PLANNING),
    ];
    state.players[0].selected_tactic = None;
    state.players[1].selected_tactic = None;
    state.tactics_selection_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_tactic_selector = Some(state.players[0].id.clone());
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        1,
        LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_PLANNING),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::FullTurn,
        },
    );
    assert_eq!(
        state.players[0].pure_mana.len(),
        1,
        "round-start glade mana must be granted when entering FullTurn GhostlyAttack"
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Gold);

    // 3. The Right Moment extra turn + LimitedCombat.
    let mut state = setup_2p_ghostly(63);
    enter_player_turns(&mut state);
    place_glade(&mut state);
    queue_brown(&mut state);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[0].tactic_state.extra_turn_pending = true;
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 0, LegalAction::EndTurn);
    assert!(state.players[0].pure_mana.is_empty());
    finish_limited_combat(&mut state, &mut undo);
    assert_eq!(
        state.players[0].pure_mana.len(),
        1,
        "The Right Moment glade mana must survive LimitedCombat"
    );

    // 4. Time Bending extra turn + LimitedCombat.
    let mut state = setup_2p_ghostly(64);
    enter_player_turns(&mut state);
    place_glade(&mut state);
    queue_brown(&mut state);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let p0_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("test_time_bending"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::TimeBendingActive,
        },
        created_at_round: state.round,
        created_by_player_id: p0_id,
    });
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 0, LegalAction::EndTurn);
    assert!(state.players[0].pure_mana.is_empty());
    finish_limited_combat(&mut state, &mut undo);
    assert_eq!(
        state.players[0].pure_mana.len(),
        1,
        "Time Bending glade mana must survive LimitedCombat"
    );
}

#[test]
fn ghostly_suppresses_soul_harvester_crystals() {
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_types::state::Crystals;

    const TEST_ENEMY_ID: &str = "enemy_soul_test";
    const TEST_SOUL_HARVESTER_MOD: &str = "test_soul_harvester";

    let mut state = setup_2p_ghostly(65);
    enter_player_turns(&mut state);
    let p0_id = state.players[0].id.clone();
    state.players[0].crystals = Crystals::default();
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state.players[0].combat_accumulator.attack.ranged = 10;
    state.players[0]
        .combat_accumulator
        .attack
        .ranged_elements
        .physical = 10;
    let tok = state
        .ghostly_attacks
        .as_mut()
        .unwrap()
        .brown_token
        .take()
        .unwrap();
    state
        .ghostly_attacks
        .as_mut()
        .unwrap()
        .queued_attacks
        .insert(0, vec![tok]);
    state.current_player_index = 1;
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 1, LegalAction::EndTurn);
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveGhostlyAttack {
            decision: GhostlyAttackDecision::FullTurn,
        },
    );

    let prowlers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 999));
    let enemy = make_enemy(
        TEST_ENEMY_ID,
        ENEMY_PROWLERS,
        CombatEnemyOrigin::EncounterOnly {
            token_id: Some(prowlers_tok),
        },
        None,
    );
    state.combat.as_deref_mut().unwrap().enemies = vec![enemy];
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_SOUL_HARVESTER_MOD),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 1,
            track_by_attack: false,
        },
        created_at_round: state.round,
        created_by_player_id: p0_id,
    });

    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::SubsetSelect { index: 0 },
    );
    apply_action(&mut state, &mut undo, 0, LegalAction::ResolveAttack);

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].crystals, Crystals::default());
    let still_limit_one = state.active_modifiers.iter().any(|m| {
        matches!(
            m.effect,
            ModifierEffect::SoulHarvesterCrystalTracking { limit: 1, .. }
        )
    });
    assert!(
        still_limit_one,
        "GhostlyAttack must not consume SoulHarvesterCrystalTracking limit"
    );
}

#[test]
fn ghostly_client_state_projects_pending_attack_while_awaiting_response() {
    let mut state = setup_2p_ghostly(17);
    enter_player_turns(&mut state);
    let mut undo = UndoStack::new();

    let initial_ga = state.ghostly_attacks.clone().unwrap();
    let initial_brown = initial_ga.brown_token.clone().expect("brown token drawn");
    let initial_red = initial_ga.red_token.clone().expect("red token drawn");
    let expected_tokens = vec![initial_brown.clone(), initial_red.clone()];
    let expected_enemies: Vec<EnemyId> = expected_tokens
        .iter()
        .map(|tid| EnemyId::from(mk_data::enemy_piles::enemy_id_from_token(tid)))
        .collect();

    // Level P0 from 4 -> 5 while P1 is at level 1 -> triggers Both (Brown + Red).
    state.players[0].level = 4;
    state.players[0].fame = LEVEL_THRESHOLDS[4] as i32;
    process_level_ups_pub(&mut state, 0);
    state.players[0].pending.active = None;
    state.players[0].pending.deferred.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 5];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    // End P0's turn -> revealed tokens move into queued_attacks; no pending_attack yet.
    apply_action(&mut state, &mut undo, 0, LegalAction::EndTurn);
    let client_queued = to_client_state(&state, &p0_id)
        .ghostly_attacks
        .expect("ghostly_attacks projected");
    assert_eq!(client_queued.queued_attacks.len(), 1);
    assert_eq!(client_queued.queued_attacks[0].player_id, p0_id);
    assert_eq!(client_queued.queued_attacks[0].token_ids, expected_tokens);
    assert_eq!(client_queued.queued_attacks[0].enemy_ids, expected_enemies);
    assert!(
        client_queued.pending_attack.is_none(),
        "pending_attack must be None before the ghostly attack prompt triggers"
    );
    let queued_json = serde_json::to_value(&client_queued).expect("serialize ClientGhostlyAttacksState");
    assert!(
        queued_json.get("pendingAttack").is_none(),
        "pendingAttack must be omitted from JSON when None"
    );

    // End P1's turn -> P0's ghostly attack triggers (AwaitingResponse) and leaves queued_attacks.
    apply_action(&mut state, &mut undo, 1, LegalAction::EndTurn);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::GhostlyAttack(_))
    ));
    assert_eq!(
        state.pending_ghostly_attack.as_ref().map(|a| a.phase),
        Some(GhostlyAttackPhase::AwaitingResponse)
    );

    // Both the prompted player and observers see the revealed attacking enemies in pending_attack.
    for viewer_id in [&p0_id, &p1_id] {
        let client_ga = to_client_state(&state, viewer_id)
            .ghostly_attacks
            .expect("ghostly_attacks projected while awaiting response");
        assert!(
            client_ga.queued_attacks.is_empty(),
            "triggered attack should no longer sit in queued_attacks"
        );
        let pending_json = serde_json::to_value(&client_ga).expect("serialize pending_attack");
        assert_eq!(
            pending_json
                .get("pendingAttack")
                .and_then(|v| v.get("playerId"))
                .and_then(|v| v.as_str()),
            Some(p0_id.as_str())
        );
        let pending = client_ga
            .pending_attack
            .expect("pending_attack must project revealed enemies while AwaitingResponse");
        assert_eq!(pending.player_id, p0_id);
        assert_eq!(pending.token_ids, expected_tokens);
        assert_eq!(pending.enemy_ids, expected_enemies);
    }

    // Once P0 responds with LimitedCombat or FullTurn, pending_attack clears (combat is active).
    for decision in [
        GhostlyAttackDecision::LimitedCombat,
        GhostlyAttackDecision::FullTurn,
    ] {
        let mut branch_state = state.clone();
        let mut branch_undo = UndoStack::new();
        apply_action(
            &mut branch_state,
            &mut branch_undo,
            0,
            LegalAction::ResolveGhostlyAttack { decision },
        );
        let client_after = to_client_state(&branch_state, &p0_id)
            .ghostly_attacks
            .expect("ghostly_attacks projected after response");
        assert!(
            client_after.pending_attack.is_none(),
            "pending_attack must clear once decision {decision:?} enters combat"
        );
    }
}



