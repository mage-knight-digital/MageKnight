//! Integration tests for PvP combat initiation, conditions (`#452`), and
//! Defender Attendance (`#453`).

use arrayvec::ArrayVec;
use mk_data::cards::{CARD_BANNER_OF_GLORY, CARD_MARCH, CARD_RAGE, CARD_WOUND};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    first_reconnaissance_2p, full_conquest_2p, full_conquest_3p, lost_relic_competitive_3p,
    SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_CONQUEST_3P,
    SCENARIO_LOST_RELIC_COMPETITIVE_3P,
};
use mk_data::skills::{
    SKILL_ARYTHEA_MOTIVATION, SKILL_TOVAK_RESISTANCE_BREAK, SKILL_TOVAK_SHIELD_MASTERY,
};
use mk_data::tactics::{
    TACTIC_MANA_SEARCH, TACTIC_MANA_STEAL, TACTIC_SPARING_POWER, TACTIC_THE_RIGHT_MOMENT,
};
use mk_data::units::UNIT_FORESTERS;
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action, ApplyError};
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::{end_turn, forfeit_turn, EndTurnError, EndTurnResult};
use mk_engine::legal_actions::{active_player_id, enumerate_legal_actions_with_undo};
use mk_engine::movement::{execute_move, MoveError};
use mk_engine::pvp::{
    apply_choose_pvp_attendance, can_player_activate_skill, defender_can_fully_attend,
    finish_pvp_combat, is_pvp_partial_defender, validate_pvp_initiation,
};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    EnemyColor, Hero, ManaColor, PvpBlockReason, PvpCombatPhase, PvpDefenderAttendance,
    PvpSubPhase, RampagingEnemyType, RoundPhase, SiteType, Terrain, TileId, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, EnemyId, EnemyTokenId, PlayerId, SkillId, SourceDieId, TacticId, UnitId,
    UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, TacticDecisionData};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, PendingTacticDecision};
use mk_types::state::{
    HexEnemy, HexState, InteractiveSkillPlacement, InteractiveSkillPayload, ManaToken,
    ManaTokenSource, MasterOfChaosState, PlayerFlags, PlayerUnit, PursuingEnemy,
    ReturnedSourceOpening, Site, SourceDie,
};

fn setup_pvp_2p(seed: u32) -> mk_types::state::GameState {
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
    state
}

fn setup_pvp_3p(seed: u32) -> mk_types::state::GameState {
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        full_conquest_3p(),
        SCENARIO_FULL_CONQUEST_3P,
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
    state
}

fn ensure_hex(state: &mut mk_types::state::GameState, coord: HexCoord, site_type: Option<SiteType>) {
    let hex = state.map.hexes.entry(coord.key()).or_insert_with(|| HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        enemies: ArrayVec::new(),
        rampaging_enemies: ArrayVec::new(),
        shield_tokens: Vec::new(),
        ruins_token: None,
    });
    hex.terrain = Terrain::Plains;
    hex.rampaging_enemies.clear();
    hex.enemies.clear();
    hex.site = site_type.map(|st| Site {
        site_type: st,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
}

#[test]
fn validate_pvp_initiation_covers_all_block_reasons() {
    let mut state = setup_pvp_2p(1);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);

    // Valid baseline.
    assert_eq!(validate_pvp_initiation(&state, 0, 1), Ok(()));

    // SelfTarget.
    assert_eq!(
        validate_pvp_initiation(&state, 0, 0),
        Err(PvpBlockReason::SelfTarget)
    );

    // CombatAlreadyActive.
    let mut s = state.clone();
    s.combat = Some(Box::new(Default::default()));
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::CombatAlreadyActive)
    );

    // PvpDisabledByScenario.
    let mut s = create_multiplayer_game(
        1,
        &[Hero::Arythea, Hero::Tovak],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    s.round_phase = RoundPhase::PlayerTurns;
    s.players[0].position = Some(hex);
    s.players[1].position = Some(hex);
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::PvpDisabledByScenario)
    );

    // EndOfRoundAnnounced.
    let mut s = state.clone();
    s.end_of_round_announced_by = Some(PlayerId::from("player_1"));
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::EndOfRoundAnnounced)
    );

    // EndGameTriggered.
    let mut s = state.clone();
    s.scenario_end_triggered = true;
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::EndGameTriggered)
    );

    // TargetEliminated.
    let mut s = state.clone();
    s.players[1].flags.insert(PlayerFlags::ELIMINATED);
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::TargetEliminated)
    );

    // AggressorAlreadyActed.
    let mut s = state.clone();
    s.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::AggressorAlreadyActed)
    );

    // MissingPosition / NotOnSameHex.
    let mut s = state.clone();
    s.players[0].position = None;
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::MissingPosition)
    );
    let mut s = state.clone();
    s.players[1].position = Some(HexCoord::new(2, 0));
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::NotOnSameHex)
    );

    // ForbiddenSiteType (open Portal, normal City).
    let mut s = state.clone();
    ensure_hex(&mut s, hex, Some(SiteType::Portal));
    s.portal_closed = false;
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::ForbiddenSiteType(SiteType::Portal))
    );
    let mut s = state.clone();
    ensure_hex(&mut s, hex, Some(SiteType::City));
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::ForbiddenSiteType(SiteType::City))
    );

    // Closed Portal and destroyed City allow PvP.
    let mut s = state.clone();
    ensure_hex(&mut s, hex, Some(SiteType::Portal));
    s.portal_closed = true;
    assert_eq!(validate_pvp_initiation(&s, 0, 1), Ok(()));

    let mut s = create_multiplayer_game(
        1,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        lost_relic_competitive_3p(),
        SCENARIO_LOST_RELIC_COMPETITIVE_3P,
    );
    s.round_phase = RoundPhase::PlayerTurns;
    for p in &mut s.players {
        p.pending = Default::default();
    }
    ensure_hex(&mut s, hex, Some(SiteType::City));
    s.map.hexes.get_mut(&hex.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    s.players[0].position = Some(hex);
    s.players[1].position = Some(hex);
    assert_eq!(validate_pvp_initiation(&s, 0, 1), Ok(()));

    // DefenderTokenFlipped.
    let mut s = state.clone();
    s.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    assert_eq!(
        validate_pvp_initiation(&s, 0, 1),
        Err(PvpBlockReason::DefenderTokenFlipped)
    );
}

#[test]
fn pass_through_and_occupied_hex_restrictions_plus_fortification() {
    let mut state = setup_pvp_2p(2);
    let origin = HexCoord::new(0, 0);
    let occupied = HexCoord::new(1, 0);
    let onward = HexCoord::new(2, 0);
    ensure_hex(&mut state, origin, None);
    ensure_hex(&mut state, occupied, Some(SiteType::Village));
    ensure_hex(&mut state, onward, None);

    state.players[0].position = Some(origin);
    state.players[0].move_points = 6;
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[1].position = Some(occupied);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: occupied,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert!(state.pvp_combat.is_none());
    assert_eq!(state.players[0].last_move_from, Some(origin));

    // On occupied non-exempt hex: InitiatePvp offered, Move onward offered,
    // BeginInteraction / DeclareRest / EndTurn suppressed and rejected directly.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::InitiatePvp { target_player_id } if target_player_id.as_str() == "player_1"
    )));
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == onward)));
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BeginInteraction | LegalAction::DeclareRest | LegalAction::EndTurn)));
    assert_eq!(end_turn(&mut state, 0).unwrap_err(), EndTurnError::MustInitiatePvp);
    let epoch = state.action_epoch;
    assert!(matches!(
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch),
        Err(ApplyError::InternalError(_))
    ));
    assert!(matches!(
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch),
        Err(ApplyError::InternalError(_))
    ));

    // Initiating on Village sets is_at_fortified_site = false and preserves aggressor_origin.
    let mut village_pvp = state.clone();
    let mut v_undo = UndoStack::new();
    let epoch = village_pvp.action_epoch;
    let res = apply_legal_action(
        &mut village_pvp,
        &mut v_undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: PlayerId::from("player_1"),
        },
        epoch,
    )
    .unwrap();
    let pvp = village_pvp.pvp_combat.as_ref().unwrap();
    assert!(!pvp.is_at_fortified_site);
    assert_eq!(pvp.aggressor_origin, Some(origin));
    assert!(res.events.iter().any(|e| matches!(e, GameEvent::PvpCombatStarted { .. })));

    // Client projection points currentPlayerId at defender without changing turn_owner / current_player_index.
    assert_eq!(active_player_id(&village_pvp).map(|id| id.as_str()), Some("player_1"));
    assert_eq!(
        village_pvp.turn_order[village_pvp.current_player_index as usize].as_str(),
        "player_0"
    );
    let client = to_client_state(&village_pvp, &PlayerId::from("player_0"));
    assert_eq!(client.current_player_id.as_str(), "player_1");
    assert!(client.pvp_combat.is_some());

    // Moving onward restores EndTurn.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: onward,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::EndTurn));

    // Mage Tower sets is_at_fortified_site = true.
    let mut tower_state = setup_pvp_2p(3);
    ensure_hex(&mut tower_state, occupied, Some(SiteType::MageTower));
    tower_state
        .map
        .hexes
        .get_mut(&occupied.key())
        .unwrap()
        .site
        .as_mut()
        .unwrap()
        .is_conquered = true;
    tower_state.players[0].position = Some(occupied);
    tower_state.players[1].position = Some(occupied);
    let mut t_undo = UndoStack::new();
    let epoch = tower_state.action_epoch;
    apply_legal_action(
        &mut tower_state,
        &mut t_undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: PlayerId::from("player_1"),
        },
        epoch,
    )
    .unwrap();
    assert!(tower_state.pvp_combat.as_ref().unwrap().is_at_fortified_site);
}

#[test]
fn provocation_into_occupied_hex_blocked_unless_ignore_provoke_active() {
    let mut state = setup_pvp_2p(4);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let ramp = HexCoord::new(0, 1); // common neighbor of (0,0) and (1,0)
    assert_eq!(origin.distance(ramp), 1);
    assert_eq!(target.distance(ramp), 1);
    ensure_hex(&mut state, origin, None);
    ensure_hex(&mut state, target, None);
    ensure_hex(&mut state, ramp, None);
    let ramp_hex = state.map.hexes.get_mut(&ramp.key()).unwrap();
    ramp_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    ramp_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;
    state.players[1].position = Some(target);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target: t, .. } if *t == target)));
    assert_eq!(
        execute_move(&mut state, 0, target).unwrap_err(),
        MoveError::ProvokesRampagingIntoOccupiedHex
    );

    // IgnoreRampagingProvoke allows entry.
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("ignore_provoke"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: PlayerId::from("player_0"),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::IgnoreRampagingProvoke,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from("player_0"),
    });
    assert!(execute_move(&mut state, 0, target).is_ok());
}

#[test]
fn disallowed_pvp_on_non_exempt_hex_still_blocks_site_actions_but_allows_end_turn() {
    let mut state = setup_pvp_2p(5);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, Some(SiteType::Village));
    state.players[0].position = Some(hex);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN | PlayerFlags::HAS_MOVED_THIS_TURN);
    state.players[1].position = Some(hex);
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Disallowed PvP (defender token flipped) blocks InitiatePvp; shared non-exempt hex
    // still blocks site interactions (BeginInteraction); arriving via movement
    // (HAS_MOVED_THIS_TURN) blocks DeclareRest; EndTurn remains legal.
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::InitiatePvp { .. } | LegalAction::BeginInteraction)));
    assert!(!legal.actions.contains(&LegalAction::DeclareRest));
    assert!(legal.actions.contains(&LegalAction::EndTurn));
}

#[test]
fn wound_only_hand_unlocked_by_pre_attendance_plunder_or_sparing_power() {
    let mut state = setup_pvp_2p(6);
    let village = HexCoord::new(1, 0);
    ensure_hex(&mut state, village, Some(SiteType::Village));
    state.players[0].position = Some(village);
    state.players[1].position = Some(village);
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    undo.save(&state);
    assert!(undo.can_undo());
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
    // InitiatePvp itself must immediately create an undo checkpoint.
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
    assert!(!defender_can_fully_attend(&state.players[1]));
    // Unconquered village triggers PlunderDecision before attendance choice.
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PlunderDecision)
    ));
    // Rejected ChoosePvpAttendance must preserve existing undo history.
    undo.save(&state);
    assert!(undo.can_undo());
    let epoch = state.action_epoch;
    assert!(matches!(
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ChoosePvpAttendance {
                attendance: PvpDefenderAttendance::Full
            },
            epoch
        ),
        Err(ApplyError::InternalError(_))
    ));
    assert!(undo.can_undo());

    // Plundering draws 2 non-wound cards; defender's cross-player action checkpoints undo.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::PlunderSite, epoch).unwrap();
    assert!(undo.is_checkpoint_active());
    assert!(defender_can_fully_attend(&state.players[1]));

    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(legal.actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Full
    }));
    assert!(legal.actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Partial
    }));
}

#[test]
fn partial_attendance_stashes_mana_steal_and_preserves_resources_on_cleanup() {
    let mut state = setup_pvp_3p(7);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].crystals.red = 2;
    state.players[1].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[1].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::ManaSteal,
    ));
    state.players[1].skills.push(SkillId::from(SKILL_TOVAK_SHIELD_MASTERY));
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from("die_0"),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    // Return of Source Opening owned by player_2 should settle crystal without pausing on reroll.
    state.pending_source_opening_returns.push(ReturnedSourceOpening {
        owner_id: PlayerId::from("player_2"),
        returning_player_id: PlayerId::from("player_1"),
        used_die_count_at_return: 0,
    });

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

    // Both ManaSteal resolution and ChoosePvpAttendance are offered.
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(legal.actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Partial
    }));
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ResolveTacticDecision { .. })));

    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpAttendanceChosen { player_id, attendance: PvpDefenderAttendance::Partial }
            if player_id.as_str() == "player_1"
    )));
    assert_eq!(state.pvp_combat.as_ref().unwrap().phase, PvpCombatPhase::RangedSiege);
    assert_eq!(state.pvp_combat.as_ref().unwrap().sub_phase, PvpSubPhase::Attack);
    assert_eq!(
        state
            .pvp_combat
            .as_ref()
            .unwrap()
            .current_attacker_id
            .as_ref()
            .map(|id| id.as_str()),
        Some("player_1")
    );
    assert!(is_pvp_partial_defender(&state, 1));
    assert!(!state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(state.players[1].pending.stashed_turn_start_pending.is_some());

    // Partial defender cannot use non-Motivation skills in combat.
    let sm_def = mk_data::skills::get_skill(SKILL_TOVAK_SHIELD_MASTERY).unwrap();
    assert!(!can_player_activate_skill(&state, 1, &sm_def));

    // Simulate spending an extra Source die granted by Source Opening (owner: player_2).
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("extra_die"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_GOLDYX_SOURCE_OPENING),
            player_id: PlayerId::from("player_2"),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from("player_2"),
    });
    state.players[1].used_die_ids.push(SourceDieId::from("die_0"));
    state.source.dice[0].taken_by_player_id = Some(PlayerId::from("player_1"));
    state.players[1].play_area.push(CardId::from(CARD_RAGE));

    let red_before_p2 = state.players[2].crystals.red;
    finish_pvp_combat(&mut state);
    assert!(state.pvp_combat.is_none());
    assert!(state.pending_cooperative_assault_end_turn.is_none());
    assert!(state.pending_source_opening_returns.is_empty());
    assert_eq!(state.players[2].crystals.red, red_before_p2 + 1);
    assert!(state.players[1].pure_mana.is_empty());
    assert!(state.players[1].play_area.is_empty());
    assert_eq!(state.players[1].discard, vec![CardId::from(CARD_RAGE)]);
    assert_eq!(state.players[1].hand, vec![CardId::from(CARD_MARCH)]);
    assert_eq!(state.players[1].crystals.red, 2);
    assert!(!state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
}

#[test]
fn sparing_power_partial_preserves_used_flag_to_block_double_stash() {
    let mut state = setup_pvp_2p(8);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];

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
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
    ));

    // Stash during pre-attendance, then choose Partial.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerStash,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[1]
        .flags
        .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();
    finish_pvp_combat(&mut state);
    assert!(state.players[1]
        .flags
        .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN));

    // Aggressor ends turn -> defender's regular turn starts with SPARING_POWER_USED_THIS_TURN
    // still set so SparingPower is NOT re-offered (cleared at the end of that regular turn).
    let result = end_turn(&mut state, 0).unwrap();
    assert!(matches!(result, EndTurnResult::NextPlayer { next_player_idx: 1 }));
    assert!(state.players[1].pending.active.is_none());
    assert!(state.players[1]
        .flags
        .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN));
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let _ = end_turn(&mut state, 1).unwrap();
    assert!(!state.players[1]
        .flags
        .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN));
}

#[test]
fn full_attendance_waits_for_tactic_pending_then_sequences_post_combat_and_skips_next_turn() {
    let mut state = setup_pvp_2p(9);
    let glade = HexCoord::new(1, 0);
    ensure_hex(&mut state, glade, Some(SiteType::MagicalGlade));
    state.players[0].position = Some(glade);
    state.players[1].position = Some(glade);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck.clear();
    state.players[1].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::ManaSteal,
    ));
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from("die_red"),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    // Place an interactive skill before Full Attendance (should expire on Full start).
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        owner_id: PlayerId::from("player_1"),
        skill_id: SkillId::from(SKILL_TOVAK_RESISTANCE_BREAK),
        payload: InteractiveSkillPayload::PrayerOfWeather,
        placement_turn: 0,
    });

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

    // Choose Full while ManaSteal is still pending.
    let epoch = state.action_epoch;
    apply_choose_pvp_attendance(&mut state, 1, PvpDefenderAttendance::Full).unwrap();
    let _ = epoch;
    assert!(state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE));
    // Old interactive skill expired; Glade granted Gold mana during Day.
    assert!(state.interactive_skill_center.is_empty());
    assert!(state.players[1]
        .pure_mana
        .iter()
        .any(|m| m.color == ManaColor::Gold));
    // Stays in DefenderAttendance until ManaSteal resolves.
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::DefenderAttendance
    );
    assert!(!enumerate_legal_actions_with_undo(&state, 1, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ChoosePvpAttendance { .. })));

    // Resolving ManaSteal automatically transitions into RangedSiege with defender first.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::ManaSteal { die_index: 0 },
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::RangedSiege
    );
    assert_eq!(
        state
            .pvp_combat
            .as_ref()
            .unwrap()
            .current_attacker_id
            .as_ref()
            .map(|id| id.as_str()),
        Some("player_1")
    );

    // Finish combat -> sequences Aggressor then Defender via CooperativeAssaultEndTurn.
    finish_pvp_combat(&mut state);
    assert!(state.pending_cooperative_assault_end_turn.is_some());
    assert_eq!(active_player_id(&state).map(|id| id.as_str()), Some("player_0"));

    // Aggressor finishes EndTurn -> Defender gets post-combat EndTurn window.
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let _ = end_turn(&mut state, 0).unwrap();
    assert_eq!(active_player_id(&state).map(|id| id.as_str()), Some("player_1"));

    // Empty defender's hand and deck before their Full post-combat EndTurn:
    // flipped Round Order token must NOT announce End of Round.
    state.players[1].hand.clear();
    state.players[1].deck.clear();
    let res = end_turn(&mut state, 1).unwrap();
    assert!(state.end_of_round_announced_by.is_none());
    // Defender's next regular turn is skipped, flipping the token back up and returning to player_0.
    assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 0 }));
    assert!(!state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
}

#[test]
fn motivation_unlocks_full_attendance_and_preserves_master_of_chaos_for_partial() {
    let mut state = setup_pvp_2p(10);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
    state.players[1].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Red,
        free_rotate_available: true,
    });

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
    assert!(!defender_can_fully_attend(&state.players[1]));

    let motivation_action = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_ARYTHEA_MOTIVATION),
    };
    let pre_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(pre_legal.actions.contains(&motivation_action));
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 1, &motivation_action, epoch).unwrap();
    // Using Motivation during DefenderAttendance must NOT consume Defender's Master of Chaos free rotate.
    assert!(
        state.players[1]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available
    );
    assert!(defender_can_fully_attend(&state.players[1]));
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(legal.actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Full
    }));
}

#[test]
fn sparing_power_take_unlocks_full_and_unused_sparing_power_reoffers_on_regular_turn() {
    // 1. SparingPowerTake unlocks Full attendance on a wound-only hand.
    let mut state = setup_pvp_2p(11);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1]
        .tactic_state
        .sparing_power_stored
        .push(CardId::from(CARD_MARCH));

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
    assert!(!defender_can_fully_attend(&state.players[1]));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerTake,
        },
        epoch,
    )
    .unwrap();
    assert!(defender_can_fully_attend(&state.players[1]));
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(legal.actions.contains(&LegalAction::ChoosePvpAttendance {
        attendance: PvpDefenderAttendance::Full
    }));

    // 2. Partial without using SparingPower still re-offers SparingPower on Defender's regular turn.
    let mut state2 = setup_pvp_2p(12);
    ensure_hex(&mut state2, hex, None);
    state2.players[0].position = Some(hex);
    state2.players[1].position = Some(hex);
    state2.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state2.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state2.players[1].deck = vec![CardId::from(CARD_RAGE)];
    let mut undo2 = UndoStack::new();
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: PlayerId::from("player_1"),
        },
        epoch,
    )
    .unwrap();
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();
    assert!(!state2.players[1]
        .flags
        .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN));
    finish_pvp_combat(&mut state2);
    let res = end_turn(&mut state2, 0).unwrap();
    assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 1 }));
    assert!(matches!(
        state2.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
    ));
}

#[test]
fn initiate_mana_search_is_enumerated_and_executable_in_defender_attendance() {
    let mut state = setup_pvp_2p(13);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from("die_0"),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    }];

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

    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(legal.actions.contains(&LegalAction::InitiateManaSearch));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::InitiateManaSearch,
        epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::SubsetSelection(_))
    ));
}

#[test]
fn interactive_skill_placed_during_full_attendance_survives_skipped_turn() {
    let mut state = setup_pvp_2p(14);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE)];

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
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
        epoch,
    )
    .unwrap();
    // Place an interactive skill during Full Attendance combat (after turn-start expiry ran).
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        owner_id: PlayerId::from("player_1"),
        skill_id: SkillId::from(SKILL_TOVAK_RESISTANCE_BREAK),
        payload: InteractiveSkillPayload::PrayerOfWeather,
        placement_turn: state.turn_number,
    });
    finish_pvp_combat(&mut state);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let _ = end_turn(&mut state, 0).unwrap();
    let _ = end_turn(&mut state, 1).unwrap();
    // Skipping Defender's regular turn must NOT expire the interactive skill placed during Full Attendance.
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert_eq!(state.interactive_skill_center[0].owner_id.as_str(), "player_1");
}

#[test]
fn announce_end_of_round_blocked_after_moving_onto_occupied_hex_with_eligible_pvp_target() {
    let mut state = setup_pvp_2p(15);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    ensure_hex(&mut state, origin, None);
    ensure_hex(&mut state, target, None);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 4;
    state.players[0].deck.clear();
    state.players[1].position = Some(target);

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
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::AnnounceEndOfRound));
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AnnounceEndOfRound, epoch)
        .unwrap_err();
    assert!(
        matches!(err, ApplyError::InternalError(ref msg) if msg.contains("AnnounceEndOfRound")),
        "unexpected error: {err:?}"
    );
}

#[test]
fn partial_defender_two_source_opening_returns_do_not_double_credit_single_extra_die() {
    let mut state = setup_pvp_3p(16);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from("die_0"),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: Some(PlayerId::from("player_1")),
    }];
    state.players[1].used_die_ids.push(SourceDieId::from("die_0"));
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("so_1"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_GOLDYX_SOURCE_OPENING),
            player_id: PlayerId::from("player_0"),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from("player_0"),
    });
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("so_2"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_GOLDYX_SOURCE_OPENING),
            player_id: PlayerId::from("player_2"),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from("player_2"),
    });
    state.pending_source_opening_returns = vec![
        ReturnedSourceOpening {
            owner_id: PlayerId::from("player_0"),
            returning_player_id: PlayerId::from("player_1"),
            used_die_count_at_return: 0,
        },
        ReturnedSourceOpening {
            owner_id: PlayerId::from("player_2"),
            returning_player_id: PlayerId::from("player_1"),
            used_die_count_at_return: 0,
        },
    ];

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
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();
    let p0_red = state.players[0].crystals.red;
    let p2_red = state.players[2].crystals.red;
    finish_pvp_combat(&mut state);
    assert!(state.pending_source_opening_returns.is_empty());
    assert_eq!(
        (state.players[0].crystals.red - p0_red) + (state.players[2].crystals.red - p2_red),
        1,
        "only one owner should receive a crystal for the single spent extra die"
    );
}

#[test]
fn village_plunder_offered_before_sparing_power_in_defender_attendance() {
    let mut state = setup_pvp_2p(17);
    let village = HexCoord::new(1, 0);
    ensure_hex(&mut state, village, Some(SiteType::Village));
    state.players[0].position = Some(village);
    state.players[1].position = Some(village);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE)];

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
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PlunderDecision)
    ));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::DeclinePlunder, epoch).unwrap();
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
    ));
}

#[test]
fn direct_apply_site_action_on_shared_hex_rejects_before_pursuit_mutates_state() {
    let mut state = setup_pvp_2p(18);
    state.scenario_config.pursuit_variant = true;
    let hex = HexCoord::new(1, 0);
    let mid_hex = HexCoord::new(2, 0);
    let pursuer_hex = HexCoord::new(3, 0);
    ensure_hex(&mut state, hex, Some(SiteType::Village));
    ensure_hex(&mut state, mid_hex, None);
    ensure_hex(&mut state, pursuer_hex, None);
    state.players[0].position = Some(hex);
    state.players[0].move_points = 4;
    state.players[1].position = Some(hex);
    state.pursuing_enemies.push(PursuingEnemy {
        id: 1,
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        enemy_id: EnemyId::from(ENEMY_PROWLERS),
        color: EnemyColor::Gray,
        target_player_id: PlayerId::from("player_0"),
        coord: pursuer_hex,
        is_flipped: false,
        rampaging_type: None,
        from_setup_tile: false,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
        .unwrap_err();
    assert!(
        matches!(
            err,
            ApplyError::InternalError(ref msg)
                if msg.contains("BeginInteraction") && msg.contains("non-exempt hex")
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(state.players[0].move_points, 4);
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN));
    assert_eq!(state.pursuing_enemies[0].coord, pursuer_hex);
    assert!(state.combat.is_none());

    // Unshared control: moving player_1 off the hex lets pursuit run before BeginInteraction.
    state.players[1].position = Some(HexCoord::new(0, 0));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN));
    assert_eq!(state.players[0].move_points, 0);
    assert_eq!(state.pursuing_enemies[0].coord, mid_hex);
}

#[test]
fn rejected_initiate_pvp_preserves_undo_and_attendance_checkpoints_undo() {
    let mut state = setup_pvp_2p(19);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);

    // Rejected InitiatePvp (wrong player) preserves prior undo history.
    let mut undo = UndoStack::new();
    undo.save(&state);
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: PlayerId::from("player_0"),
        },
        epoch,
    )
    .is_err());
    assert!(undo.can_undo());

    // Successful InitiatePvp clears undo history immediately.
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
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());

    // Successful ChoosePvpAttendance clears any saved undo history immediately.
    undo.save(&state);
    assert!(undo.can_undo());
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
}

#[test]
fn depleted_player_on_rival_hex_offers_pvp_and_blocks_dodging() {
    // 1. After moving onto an occupied hex with empty hand & deck and no announcement:
    //    offers InitiatePvp and omits AnnounceEndOfRound.
    let mut state = setup_pvp_2p(20);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    ensure_hex(&mut state, origin, None);
    ensure_hex(&mut state, target, None);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 4;
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[1].position = Some(target);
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
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::InitiatePvp {
        target_player_id: PlayerId::from("player_1"),
    }));
    assert!(!legal.actions.contains(&LegalAction::AnnounceEndOfRound));

    // 2. When end of round is already announced by another player:
    //    PvP is disabled by `EndOfRoundAnnounced` (`pvp.rs`), so ForfeitTurn is offered
    //    and InitiatePvp is omitted.
    state.end_of_round_announced_by = Some(PlayerId::from("player_1"));
    let legal_announced = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_announced.actions.contains(&LegalAction::InitiatePvp {
        target_player_id: PlayerId::from("player_1"),
    }));
    assert!(legal_announced.actions.contains(&LegalAction::ForfeitTurn));

    // 3. Direct forfeit_turn while an eligible rival target exists (end of round not announced)
    //    mirrors end_turn's MustInitiatePvp guard.
    state.end_of_round_announced_by = None;
    assert!(matches!(
        forfeit_turn(&mut state, 0),
        Err(EndTurnError::MustInitiatePvp)
    ));
}

#[test]
fn deferred_village_plunder_runs_after_full_attendance_mana_steal_clears() {
    let mut state = setup_pvp_2p(21);
    let village = HexCoord::new(1, 0);
    ensure_hex(&mut state, village, Some(SiteType::Village));
    state.players[0].position = Some(village);
    state.players[1].position = Some(village);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    state.players[1].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::ManaSteal,
    ));
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from("die_0"),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: None,
    }];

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
    // ManaSteal blocked pre-attendance plunder check.
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
    assert!(!state.pvp_combat.as_ref().unwrap().pre_attendance_plunder_checked);

    // Choose Full while ManaSteal is pending.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().defender_attendance,
        Some(PvpDefenderAttendance::Full)
    );
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::DefenderAttendance
    );

    // Resolving ManaSteal must trigger deferred Village plunder BEFORE entering RangedSiege.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::ManaSteal { die_index: 0 },
        },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PlunderDecision)
    ));
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::DefenderAttendance
    );

    // Declining plunder now advances to RangedSiege.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::DeclinePlunder, epoch).unwrap();
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::RangedSiege
    );
}

#[test]
fn apply_level_shared_hex_guards_reject_site_rest_challenge_and_glade_actions() {
    let mut state = setup_pvp_2p(22);
    state.scenario_config.glade_activation_enabled = true;
    let hex = HexCoord::new(1, 0);
    let adj = HexCoord::new(2, 0);
    ensure_hex(&mut state, hex, Some(SiteType::Monastery));
    ensure_hex(&mut state, adj, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);

    let mut undo = UndoStack::new();
    let cases = [
        (LegalAction::EnterSite, "EnterSite"),
        (LegalAction::AltarTribute { mana_sources: vec![] }, "AltarTribute"),
        (LegalAction::BurnMonastery, "BurnMonastery"),
        (LegalAction::PerformIncantation, "PerformIncantation"),
        (LegalAction::DeclareRest, "DeclareRest"),
        (LegalAction::ChallengeRampaging { hex: adj }, "ChallengeRampaging"),
        (LegalAction::ActivateMagicalGlade { replace_player: None }, "ActivateMagicalGlade"),
    ];
    for (action, name) in cases {
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &action, epoch).unwrap_err();
        assert!(
            matches!(err, ApplyError::InternalError(ref msg) if msg.contains(name) && msg.contains("non-exempt hex")),
            "{name}: unexpected error {err:?}"
        );
    }
}

#[test]
fn forfeit_turn_clears_pvp_combat_when_no_eligible_target_blocks() {
    let mut state = setup_pvp_2p(23);
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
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
    assert!(state.pvp_combat.is_some());
    // Move defender away so eligible_pvp_targets does not block direct forfeit_turn cleanup test.
    state.players[1].position = Some(HexCoord::new(0, 0));
    forfeit_turn(&mut state, 0).unwrap();
    assert!(state.pvp_combat.is_none());
}

#[test]
fn all_wounds_with_eligible_pvp_target_enumerates_and_executes_initiate_pvp() {
    let mut state = setup_pvp_2p(24);
    let hex = HexCoord::new(1, 0);
    let retreat_hex = HexCoord::new(0, 0);
    ensure_hex(&mut state, retreat_hex, None);
    ensure_hex(&mut state, hex, None);
    state.players[0].position = Some(hex);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[1].position = Some(hex);
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let pvp_action = LegalAction::InitiatePvp {
        target_player_id: state.players[1].id.clone(),
    };
    assert!(
        legal.actions.contains(&pvp_action),
        "all_wounds_blocks_turn must still enumerate InitiatePvp when sharing a non-exempt hex with an eligible rival, got {:?}",
        legal.actions
    );
    assert!(
        !legal.actions.contains(&LegalAction::DeclareRest),
        "DeclareRest must not be offered while an eligible PvP target shares the hex"
    );

    // Direct DeclareRest must be rejected with a message referencing DeclareRest and non-exempt hex.
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch)
        .unwrap_err();
    assert!(
        matches!(err, ApplyError::InternalError(ref msg) if msg.contains("DeclareRest") && msg.contains("non-exempt hex")),
        "unexpected DeclareRest error: {err:?}"
    );

    // Execute InitiatePvp -> Partial attendance -> pass through RangedSiege & Melee -> EndTurn.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &pvp_action, epoch).unwrap();
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::DefenderAttendance
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();

    // Pass RangedSiege and Melee until PvP finishes in a draw.
    for _ in 0..8 {
        if state.pvp_combat.is_none() {
            break;
        }
        let active_id = active_player_id(&state).expect("active player during PvP");
        let active_idx = state
            .players
            .iter()
            .position(|p| p.id == *active_id)
            .unwrap();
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
    assert!(
        state.pvp_combat.is_none(),
        "PvP combat should conclude cleanly after both players pass"
    );

    // Post-combat EndTurn is now enumerated and succeeds cleanly.
    let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        post_legal.actions.contains(&LegalAction::EndTurn),
        "EndTurn must be offered after PvP combat concludes, got {:?}",
        post_legal.actions
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
}

#[test]
fn repro1_move_assign_banner_activate_right_moment_still_offers_and_completes_pvp() {
    let mut state = setup_pvp_2p(25);
    let origin = HexCoord::new(0, 0);
    let h1 = HexCoord::new(1, 0);
    ensure_hex(&mut state, origin, None);
    ensure_hex(&mut state, h1, None);

    const TEST_FORESTERS_IID: &str = "foresters_0";

    // player_0 ends turn on Plains H1; player_1 starts on origin with Foresters,
    // [CARD_BANNER_OF_GLORY, CARD_WOUND], non-empty deck, and The Right Moment.
    state.players[0].position = Some(h1);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];

    let foresters_iid = UnitInstanceId::from(TEST_FORESTERS_IID);
    state.players[1].position = Some(origin);
    state.players[1].hand = vec![
        CardId::from(CARD_BANNER_OF_GLORY),
        CardId::from(CARD_WOUND),
    ];
    state.players[1].deck = vec![CardId::from(CARD_RAGE)];
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    state.players[1].units.push(PlayerUnit {
        instance_id: foresters_iid.clone(),
        unit_id: UnitId::from(UNIT_FORESTERS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id == &state.players[1].id)
        .unwrap() as u32;

    let mut undo = UndoStack::new();

    // ActivateUnit(foresters, Move 2) -> Move(H1) -> AssignBanner -> ActivateTactic(the_right_moment).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: foresters_iid.clone(),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: h1,
            cost: 2,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AssignBanner {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: foresters_iid,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, epoch).unwrap();
    assert!(!undo.can_undo(), "ActivateTactic checkpoints undo");

    let pvp_action = LegalAction::InitiatePvp {
        target_player_id: state.players[0].id.clone(),
    };
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        legal.actions.contains(&pvp_action),
        "InitiatePvp must be enumerated after Move + AssignBanner + ActivateTactic, got {:?}",
        legal.actions
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &pvp_action, epoch).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
        epoch,
    )
    .unwrap();

    for _ in 0..8 {
        if state.pvp_combat.is_none() {
            break;
        }
        let active_id = active_player_id(&state).expect("active player during PvP");
        let active_idx = state
            .players
            .iter()
            .position(|p| p.id == *active_id)
            .unwrap();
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
    assert!(state.pvp_combat.is_none());

    let post_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(post_legal.actions.contains(&LegalAction::EndTurn));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
}
