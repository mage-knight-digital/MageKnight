//! Characterization & contract tests for action_pipeline dispatch, event synthesis,
//! and undo policy (#1257).

use super::*;
use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS, CARD_TRANQUILITY, CARD_WOUND};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
use mk_data::units::UNIT_PEASANTS;
use mk_types::effect::CardEffect;
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, PlayerId, SkillId, UnitId, UnitInstanceId};
use mk_types::modifier::{
    ActiveModifier, CombatValueType, ModifierDuration, ModifierEffect, ModifierScope,
    ModifierSource,
};
use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};

const TEST_UNIT_INSTANCE: &str = "unit_0";
const TEST_MOVE_TO_ATTACK_MOD: &str = "test_move_to_attack";

// =========================================================================
// 1. Monotonic undo & single Undone event (no phantom reverse-delta events)
// =========================================================================

#[test]
fn undo_after_move_advances_epoch_and_emits_only_undone() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    crate::setup::place_initial_tiles(&mut state);
    state.players[0].move_points = 10;
    let start_pos = state.players[0].position.unwrap();
    let player_id = state.players[0].id.clone();

    let mut undo = UndoStack::new();
    let move_res = apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { .. })
    });
    assert_ne!(state.players[0].position, Some(start_pos));
    assert!(move_res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::PlayerMoved { .. })));

    let pre_undo_epoch = state.action_epoch;
    let undo_res =
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, pre_undo_epoch).unwrap();

    assert_eq!(state.action_epoch, pre_undo_epoch + 1);
    assert_eq!(state.players[0].position, Some(start_pos));
    assert_eq!(undo_res.events, vec![GameEvent::Undone { player_id }]);
}

#[test]
fn undo_after_recruit_unit_advances_epoch_and_emits_only_undone() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    super::test_sites::place_player_on_site(&mut state, SiteType::Village);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    state.players[0].influence_points = 10;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let player_id = state.players[0].id.clone();

    let mut undo = UndoStack::new();
    let recruit_res = apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS)
    });
    assert_eq!(state.players[0].units.len(), 1);
    assert!(recruit_res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::UnitRecruited { .. })));

    let pre_undo_epoch = state.action_epoch;
    let undo_res =
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, pre_undo_epoch).unwrap();

    assert_eq!(state.action_epoch, pre_undo_epoch + 1);
    assert!(state.players[0].units.is_empty());
    assert_eq!(undo_res.events, vec![GameEvent::Undone { player_id }]);
}

#[test]
fn undo_after_wound_heal_advances_epoch_and_emits_only_undone() {
    let mut state = setup_playing_game(vec![CARD_TRANQUILITY, CARD_WOUND]);
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    let player_id = state.players[0].id.clone();

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TRANQUILITY)
    });
    // Resolve choice index 0 (Heal 1) to remove the wound from hand reversibly.
    let heal_index = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => choice
            .options
            .iter()
            .position(|effect| matches!(effect, CardEffect::GainHealing { .. }))
            .expect("Tranquility basic should offer Heal 1"),
        other => panic!("expected Tranquility choice pending, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: heal_index,
        },
        epoch,
    )
    .unwrap();
    assert!(
        !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "wound should be healed before undo"
    );

    let pre_undo_epoch = state.action_epoch;
    let undo_res =
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, pre_undo_epoch).unwrap();

    assert_eq!(state.action_epoch, pre_undo_epoch + 1);
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "wound should be restored after undo"
    );
    assert!(
        state.players[0]
            .play_area
            .iter()
            .any(|c| c.as_str() == CARD_TRANQUILITY),
        "undoing ResolveChoice must keep Tranquility in play_area rather than reverting PlayCardBasic"
    );
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::Choice(ref choice))
                if choice
                    .options
                    .iter()
                    .any(|effect| matches!(effect, CardEffect::GainHealing { .. }))
        ),
        "undoing ResolveChoice must restore the pending Heal choice"
    );
    assert_eq!(undo_res.events, vec![GameEvent::Undone { player_id }]);
}

#[test]
fn undo_after_crystal_powered_play_advances_epoch_and_emits_only_undone() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.source.dice.clear();
    state.players[0].crystals.green = 1;
    let player_id = state.players[0].id.clone();

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(state.players[0].crystals.green, 0);

    let pre_undo_epoch = state.action_epoch;
    let undo_res =
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, pre_undo_epoch).unwrap();

    assert_eq!(state.action_epoch, pre_undo_epoch + 1);
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(undo_res.events, vec![GameEvent::Undone { player_id }]);
}

// =========================================================================
// 2. Event merge ordering, event_buffer drain, ActionTaken fallback & dedup
// =========================================================================

#[test]
fn action_taken_fallback_includes_label_and_detail_for_zero_delta_action() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].move_points = 2;
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from(TEST_MOVE_TO_ATTACK_MOD),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::MoveToAttackConversion {
            cost_per_point: 1,
            attack_type: CombatValueType::Attack,
        },
        created_at_round: state.round,
        created_by_player_id: player_id.clone(),
    });

    let mut undo = UndoStack::new();
    let res = apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ConvertMoveToAttack {
                move_points: 1,
                attack_type: CombatValueType::Attack,
            }
        )
    });

    assert_eq!(
        res.events,
        vec![GameEvent::ActionTaken {
            player_id,
            action_type: "ConvertMoveToAttack".to_string(),
            detail: Some("1 move → Attack".to_string()),
        }]
    );
}

#[test]
fn end_combat_phase_deduplicates_combat_phase_changed_event() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    let phase_changed_events: Vec<_> = res
        .events
        .iter()
        .filter(|e| matches!(e, GameEvent::CombatPhaseChanged { .. }))
        .collect();
    assert_eq!(
        phase_changed_events,
        vec![&GameEvent::CombatPhaseChanged {
            phase: CombatPhase::Block,
            summary: None,
        }],
        "delta synthesis must not duplicate CombatPhaseChanged already emitted by combat_actions"
    );

    // Block -> AssignDamage with all enemy attacks blocked emits a summary-bearing
    // CombatPhaseChanged from combat_actions; if combat_actions dropped its event
    // (fallback summary: None) or event_synthesis failed to deduplicate (two events),
    // this assertion fails.
    {
        let enemy = &mut state.combat.as_mut().unwrap().enemies[0];
        enemy.is_blocked = true;
        enemy.attacks_blocked[0] = true;
    }
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    let assign_phase_events: Vec<_> = res
        .events
        .iter()
        .filter(|e| matches!(e, GameEvent::CombatPhaseChanged { .. }))
        .collect();
    assert_eq!(
        assign_phase_events,
        vec![&GameEvent::CombatPhaseChanged {
            phase: CombatPhase::AssignDamage,
            summary: Some("No unblocked damage".to_string()),
        }],
        "pipeline must preserve combat_actions summary-bearing CombatPhaseChanged without synthesizing a duplicate"
    );
}

#[test]
fn event_merge_order_places_deltas_before_transitions_and_drains_event_buffer_last() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let player_id = state.players[0].id.clone();
    // Place the player on a Blue Mine so EndTurn generates a CrystalGained delta event
    // alongside pre-event TurnEnded, RoundEnded/TurnStarted transitions, and event_buffer drain.
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::Mine,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: Some(BasicManaColor::Blue),
        deep_mine_colors: None,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });

    let buffered_event = GameEvent::ChoiceResolved {
        player_id: player_id.clone(),
        choice_index: 0,
        card_id: None,
        skill_id: None,
        chosen_description: Some("Auto".to_string()),
    };
    state.event_buffer.push(buffered_event.clone());
    state.end_of_round_announced_by = Some(player_id.clone());

    let res = apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    let turn_ended_pos = res
        .events
        .iter()
        .position(|e| matches!(e, GameEvent::TurnEnded { .. }))
        .expect("TurnEnded must be present");
    let crystal_pos = res
        .events
        .iter()
        .position(|e| matches!(e, GameEvent::CrystalGained { color: BasicManaColor::Blue, .. }))
        .expect("CrystalGained delta must be present");
    let round_ended_pos = res
        .events
        .iter()
        .position(|e| matches!(e, GameEvent::RoundEnded { .. }))
        .expect("RoundEnded must be present");
    let turn_started_pos = res
        .events
        .iter()
        .position(|e| matches!(e, GameEvent::TurnStarted { .. }))
        .expect("TurnStarted must be present");
    let buffered_pos = res
        .events
        .iter()
        .position(|e| e == &buffered_event)
        .expect("event_buffer must be drained");

    assert!(turn_ended_pos < crystal_pos);
    assert!(crystal_pos < round_ended_pos);
    assert!(round_ended_pos < turn_started_pos);
    assert!(turn_started_pos < buffered_pos);
    assert!(state.event_buffer.is_empty());
}

#[test]
fn stale_epoch_rejection_preserves_state_epoch_and_undo_stack() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.action_epoch = 7;
    let mut undo = UndoStack::new();
    undo.save(&state);
    let snapshot_before = state.clone();

    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareRest,
        6,
    )
    .unwrap_err();

    assert_eq!(
        err,
        ApplyError::StaleActionSet {
            expected: 7,
            got: 6,
        }
    );
    assert_eq!(state.action_epoch, 7);
    assert_eq!(state.players[0].flags, snapshot_before.players[0].flags);
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());
}

// =========================================================================
// 3. Cross-player undo checkpoint boundary (Ok path)
// =========================================================================

#[test]
fn cross_player_return_interactive_skill_checkpoints_active_player_undo() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    // Player 0 is still active and performs a reversible action so undo stack is non-empty.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert!(undo.depth() >= 1);

    // Non-active player (player 1) returns the interactive skill -> checkpoints active player's undo.
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        },
        epoch,
    )
    .unwrap();

    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::InteractiveSkillReturned { player_id, skill_id }
        if player_id == &PlayerId::from("player_1")
            && skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER
    )));
    assert_eq!(undo.depth(), 0);
    assert!(undo.is_checkpoint_active());
}

#[test]
fn cross_player_resolve_choice_checkpoints_active_player_undo_on_ok() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    // Active player (player 0) saves a reversible snapshot.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(undo.depth(), 1);

    // Non-active player (player 1) owns an out-of-turn choice pending.
    state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![
            CardEffect::GainMove { amount: 1 },
            CardEffect::GainInfluence { amount: 1 },
        ],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[1].move_points, 1);
    assert_eq!(undo.depth(), 0);
    assert!(undo.is_checkpoint_active());
}

// =========================================================================
// 4. Single-save invariant (no double-save) & dynamic checkpoint escalation
// =========================================================================

#[test]
fn reversible_card_unit_site_and_damage_actions_increment_undo_depth_by_one() {
    // PlayCardBasic
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { .. })
        });
        assert_eq!(undo.depth(), 1, "PlayCardBasic must save once");
    }

    // PlayCardPowered
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.source.dice.clear();
        state.players[0].crystals.green = 1;
        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardPowered { .. })
        });
        assert_eq!(undo.depth(), 1, "PlayCardPowered must save once");
    }

    // RecruitUnit
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        super::test_sites::place_player_on_site(&mut state, SiteType::Village);
        state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
        state.players[0].influence_points = 10;
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::RecruitUnit { .. })
        });
        assert_eq!(undo.depth(), 1, "RecruitUnit must save once");
    }

    // ActivateUnit
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0]
            .units
            .push(make_unit(TEST_UNIT_INSTANCE, UNIT_PEASANTS, 1, false));
        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ActivateUnit { .. })
        });
        assert_eq!(undo.depth(), 1, "ActivateUnit must save once");
    }

    // HealUnitAtSite
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        super::test_sites::place_player_on_site(&mut state, SiteType::Village);
        state.players[0]
            .units
            .push(make_unit(TEST_UNIT_INSTANCE, UNIT_PEASANTS, 1, true));
        state.players[0].influence_points = 10;
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::HealUnitAtSite { .. })
        });
        assert_eq!(undo.depth(), 1, "HealUnitAtSite must save once");
    }

    // AssignDamageToHero
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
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
        assert_eq!(undo.depth(), 1, "AssignDamageToHero must save once");
    }

    // AssignDamageToUnit
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        state.players[0]
            .units
            .push(make_unit(TEST_UNIT_INSTANCE, UNIT_PEASANTS, 1, false));
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(TEST_UNIT_INSTANCE),
            },
            epoch,
        )
        .unwrap();
        assert_eq!(undo.depth(), 1, "AssignDamageToUnit must save once");
    }
}

#[test]
fn dynamic_checkpoint_escalation_clears_stack_on_draw_and_hex_reveal() {
    // Tranquility powered draws 2 cards -> clears speculative save and activates checkpoint.
    let mut state = setup_playing_game(vec![CARD_TRANQUILITY, CARD_WOUND]);
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.source.dice.clear();
    state.players[0].crystals.green = 1;
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_TRANQUILITY)
    });
    assert_eq!(undo.depth(), 1, "entering Tranquility choice should remain reversible");
    let draw_index = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => choice
            .options
            .iter()
            .position(|effect| matches!(effect, CardEffect::DrawCards { .. }))
            .expect("Tranquility powered should offer Draw 2"),
        other => panic!("expected Tranquility choice pending, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: draw_index,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(undo.depth(), 0);
    assert!(undo.is_checkpoint_active());

    // Move that reveals an unrevealed garrison token clears stack and activates checkpoint.
    let mut move_state = setup_playing_game(vec![CARD_MARCH]);
    crate::setup::place_initial_tiles(&mut move_state);
    move_state.players[0].move_points = 10;
    let start = move_state.players[0].position.unwrap();
    let keep_coord = HexCoord::new(start.q + 1, start.r);
    let mut keep_enemies = arrayvec::ArrayVec::new();
    keep_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
            ENEMY_PROWLERS,
            1,
        )),
        color: EnemyColor::Green,
        is_revealed: false,
    });
    move_state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Plains,
            tile_id: move_state.map.tiles[0].tile_id,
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
            rampaging_enemies: Default::default(),
            enemies: keep_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    let mut move_undo = UndoStack::new();
    apply_enumerated(&mut move_state, &mut move_undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == keep_coord)
    });
    assert_eq!(move_undo.depth(), 0);
    assert!(move_undo.is_checkpoint_active());
}

// =========================================================================
// 5. Error-path undo & epoch preservation beyond commerce (RED -> GREEN)
// =========================================================================

#[test]
fn rejected_non_commerce_and_cross_player_actions_preserve_state_epoch_and_undo() {
    // 1. Rejected reversible CompleteRest (out-of-range hand index) must roll back speculative save.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].flags.insert(PlayerFlags::IS_RESTING);
        let mut undo = UndoStack::new();
        undo.save(&state);
        let before_state = state.clone();
        let epoch = state.action_epoch;

        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::CompleteRest {
                discard_hand_index: Some(99),
            },
            epoch,
        )
        .unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.action_epoch, epoch);
        assert_eq!(state.players[0].hand, before_state.players[0].hand);
        assert_eq!(state.players[0].flags, before_state.players[0].flags);
        assert_eq!(undo.depth(), 1, "rejected CompleteRest must not leak a speculative save");
        assert!(!undo.is_checkpoint_active());
    }

    // 2. Rejected irreversible ChooseLevelUpSkill (out-of-range index) must not checkpoint undo.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let mut drawn_skills = arrayvec::ArrayVec::new();
        drawn_skills.push(SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER));
        state.players[0].pending.active = Some(ActivePending::LevelUpReward(
            mk_types::pending::PendingLevelUpReward {
                level: 2,
                drawn_skills,
                phase: mk_types::pending::LevelUpRewardPhase::SelectSkill,
            },
        ));
        let mut undo = UndoStack::new();
        undo.save(&state);
        let epoch = state.action_epoch;

        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChooseLevelUpSkill {
                skill_index: 99,
                from_common_pool: true,
            },
            epoch,
        )
        .unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.action_epoch, epoch);
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::LevelUpReward(_))
            ),
            "rejected ChooseLevelUpSkill must preserve active pending"
        );
        assert_eq!(undo.depth(), 1, "rejected ChooseLevelUpSkill must not clear undo stack");
        assert!(!undo.is_checkpoint_active());

        // 2b. Rejected drawn-skill ChooseLevelUpSkill (from_common_pool: false) must preserve
        //     the exact LevelUpReward pending so a valid retry succeeds.
        let (expected_level, expected_drawn_skills, expected_phase) =
            match &state.players[0].pending.active {
                Some(ActivePending::LevelUpReward(reward)) => {
                    (reward.level, reward.drawn_skills.clone(), reward.phase)
                }
                other => panic!("expected LevelUpReward pending, got {other:?}"),
            };
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChooseLevelUpSkill {
                skill_index: 99,
                from_common_pool: false,
            },
            epoch,
        )
        .unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.action_epoch, epoch);
        match &state.players[0].pending.active {
            Some(ActivePending::LevelUpReward(reward)) => {
                assert_eq!(reward.level, expected_level);
                assert_eq!(reward.drawn_skills, expected_drawn_skills);
                assert_eq!(reward.phase, expected_phase);
            }
            other => panic!(
                "rejected drawn-skill ChooseLevelUpSkill must restore exact pending reward, got {other:?}"
            ),
        }
        assert_eq!(undo.depth(), 1, "rejected drawn-skill ChooseLevelUpSkill must not clear undo");
        assert!(!undo.is_checkpoint_active());

        // Valid retry succeeds and advances to SelectAdvancedAction (setting checkpoint on Ok).
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: false,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.action_epoch, epoch + 1);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::LevelUpReward(ref reward))
                if reward.phase == mk_types::pending::LevelUpRewardPhase::SelectAdvancedAction
        ));
        assert_eq!(undo.depth(), 0);
        assert!(undo.is_checkpoint_active());
    }

    // 3. Rejected cross-player ResolveChoice (out-of-range choice_index) must preserve active player's undo.
    {
        let (mut state, mut undo) =
            setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        assert_eq!(undo.depth(), 1);
        assert!(!undo.is_checkpoint_active());

        state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::GainMove { amount: 1 }],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        let epoch = state.action_epoch;

        let err = apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice { choice_index: 99 },
            epoch,
        )
        .unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.action_epoch, epoch);
        assert!(state.players[1].pending.has_active());
        assert_eq!(undo.depth(), 1, "rejected cross-player ResolveChoice must preserve active undo");
        assert!(!undo.is_checkpoint_active());
    }

    // 4. Rejected cross-player ReturnInteractiveSkill (skill not in center) must preserve active player's undo.
    {
        let (mut state, mut undo) =
            setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        assert_eq!(undo.depth(), 1);
        assert!(!undo.is_checkpoint_active());
        let epoch = state.action_epoch;

        let err = apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            },
            epoch,
        )
        .unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.action_epoch, epoch);
        assert_eq!(
            undo.depth(),
            1,
            "rejected cross-player ReturnInteractiveSkill must preserve active undo"
        );
        assert!(!undo.is_checkpoint_active());
    }
}

#[test]
fn subset_select_and_confirm_undo_and_event_contracts() {
    // 1. Lazy AttackTargets SubsetSelect saves once on first select, NoOp on second
    //    (without emitting another SubsetSelectionStarted), and SubsetConfirm saves once.
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS, ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal = 15;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 15;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let first = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(undo.depth(), 1, "first SubsetSelect lazily saves once");
    assert!(first.events.iter().any(|e| matches!(
        e,
        GameEvent::SubsetSelectionStarted { kind, .. } if kind == "attack_targets"
    )));

    let epoch = state.action_epoch;
    let second = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(undo.depth(), 1, "subsequent SubsetSelect must be UndoPolicy::NoOp");
    assert!(
        !second
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::SubsetSelectionStarted { .. })),
        "subsequent SubsetSelect must not emit another SubsetSelectionStarted"
    );

    let epoch = state.action_epoch;
    let confirm = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetConfirm,
        epoch,
    )
    .unwrap();
    assert_eq!(undo.depth(), 2, "reversible AttackTargets SubsetConfirm saves once");
    assert!(confirm.events.iter().any(|e| matches!(
        e,
        GameEvent::SubsetSelectionConfirmed { kind, count: 2, .. } if kind == "attack_targets"
    )));

    // 2. Rejected SubsetConfirm (no active pending) must not checkpoint undo.
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch)
        .unwrap_err();
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert_eq!(state.action_epoch, epoch);
    assert_eq!(undo.depth(), 2, "rejected SubsetConfirm must not clear undo stack");
    assert!(!undo.is_checkpoint_active());
}

#[test]
fn subset_select_first_invalid_index_preserves_pending_and_undo() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Invalid first index must fail before installing an empty SubsetSelection,
    // leaving pending.active, epoch, and undo stack untouched.
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 1 },
        epoch,
    )
    .unwrap_err();
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert!(
        state.players[0].pending.active.is_none(),
        "rejected first SubsetSelect must not leave an empty SubsetSelection installed"
    );
    assert_eq!(state.action_epoch, epoch);
    assert_eq!(undo.depth(), 0);
    assert!(!undo.is_checkpoint_active());

    // Valid index 0 still starts and auto-confirms the single-enemy selection.
    let enemy_id = state.combat.as_ref().unwrap().enemies[0]
        .instance_id
        .clone();
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.action_epoch, epoch + 1);
    assert_eq!(undo.depth(), 1);
    assert!(state.players[0].pending.active.is_none());
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.declared_attack_targets, Some(vec![enemy_id]));
    assert_eq!(combat.declared_attack_type, Some(CombatType::Melee));
    assert!(res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::SubsetSelectionStarted { .. })));
}

#[test]
fn end_combat_phase_in_attack_phase_checkpoints_undo() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();
    undo.save(&state);
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert_eq!(state.action_epoch, epoch + 1);
    assert!(state.combat.is_none(), "Attack-phase EndCombatPhase must end combat");
    assert_eq!(
        undo.depth(),
        0,
        "Attack-phase EndCombatPhase must clear prior reversible undo snapshots"
    );
    assert!(
        undo.is_checkpoint_active(),
        "Attack-phase EndCombatPhase must activate an undo checkpoint"
    );
}

#[test]
fn end_combat_phase_rejects_unresolved_cooperative_damage_preserving_state_and_undo() {
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Norowas,
        SKILL_NOROWAS_PRAYER_OF_WEATHER,
        &[ENEMY_PROWLERS, ENEMY_PROWLERS],
    );
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::AssignDamage;
        let e0 = combat.enemies[0].instance_id.clone();
        let e1 = combat.enemies[1].instance_id.clone();
        combat.enemies[0].attacks_damage_assigned[0] = false;
        combat.enemies[0].damage_assigned = false;
        let mut assignments = std::collections::BTreeMap::new();
        assignments.insert(p0_id.as_str().to_string(), vec![e0.as_str().to_string()]);
        assignments.insert(p1_id.as_str().to_string(), vec![e1.as_str().to_string()]);
        combat.enemy_assignments = Some(assignments);
        combat.cooperative_participants = vec![p0_id, p1_id];
        combat.active_cooperative_participant_idx = Some(0);
    }
    undo.save(&state);
    let epoch = state.action_epoch;

    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError("EndCombatPhase: unassigned enemy damage remains".into())
    );
    assert_eq!(state.action_epoch, epoch);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert_eq!(undo.depth(), 1, "rejected EndCombatPhase must roll back speculative save");
    assert!(!undo.is_checkpoint_active());
}

#[test]
fn begin_interaction_emits_site_interaction_started_only_on_site_hex() {
    // On a site hex -> emits SiteInteractionStarted with that site's type.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        super::test_sites::place_player_on_site(&mut state, SiteType::Village);
        let player_id = state.players[0].id.clone();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;

        let res = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::BeginInteraction,
            epoch,
        )
        .unwrap();
        assert!(state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
        assert_eq!(undo.depth(), 1);
        assert_eq!(
            res.events,
            vec![GameEvent::SiteInteractionStarted {
                player_id,
                site_type: SiteType::Village,
            }]
        );
    }

    // On a bare non-site hex without an adjacent conquered camp -> rejected cleanly without
    // mutating interaction flags or keeping a speculative undo snapshot.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let pos = state.players[0].position.unwrap();
        state.map.hexes.get_mut(&pos.key()).unwrap().site = None;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;

        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::BeginInteraction,
            epoch,
        )
        .expect_err("BeginInteraction on bare non-site hex must be rejected");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
        assert!(
            !state.players[0]
                .flags
                .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        );
        assert_eq!(undo.depth(), 0);
        assert_eq!(state.action_epoch, epoch);
    }
}
