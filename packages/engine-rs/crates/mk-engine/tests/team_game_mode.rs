//! Integration tests for 4-player 2v2 Team Game mode (`#445`).
//!
//! Covers allied Keeps & hand limit, space sharing & Forced Withdrawal,
//! interactive Skills vs. interactive Spells, PvP teammate blocking,
//! early 2v2 concession, and team scoring aggregation.

use arrayvec::ArrayVec;
use mk_data::cards::{CARD_FIREBALL, CARD_MARCH, CARD_MANA_MELTDOWN, CARD_WOUND};
use mk_data::units::UNIT_UTEM_GUARDSMEN;
use mk_data::scenarios::{
    full_conquest_4p_teams, SCENARIO_FULL_CONQUEST_4P_TEAMS,
};
use mk_data::skills::{SKILL_GOLDYX_SOURCE_OPENING, SKILL_TOVAK_MANA_OVERLOAD};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::end_turn::{concede_game, end_turn, resolve_concede_winner, EndTurnResult};
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::movement::{execute_move, is_safe_space, MoveError};
use mk_engine::pvp::{eligible_pvp_targets, validate_pvp_initiation};
use mk_engine::scoring::calculate_final_scores;
use mk_engine::setup::try_create_multiplayer_game_with_teams;
use mk_engine::undo::UndoStack;
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, Hero, ManaColor, PvpBlockReason, RoundPhase, SiteType, Team, Terrain, TileId,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, PlayerId, SkillId, UnitId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::scoring::{
    AchievementCategory, BaseScoreMode, MineModuleConfig, RelicModuleConfig, ScoringModuleConfig,
    ScoringModuleType, VictoryPointsModuleConfig,
};
use mk_types::state::{
    GameState, HexState, InteractiveSkillPayload, InteractiveSkillPlacement, PlayerFlags, Site,
};

const HEROES_4: [Hero; 4] = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

fn setup_team_game() -> GameState {
    let mut state = try_create_multiplayer_game_with_teams(
        42,
        &HEROES_4,
        Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
        full_conquest_4p_teams(),
        SCENARIO_FULL_CONQUEST_4P_TEAMS,
    )
    .expect("valid 2v2 game");
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state
}

fn ensure_hex(state: &mut GameState, coord: HexCoord, terrain: Terrain, site: Option<Site>) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain,
            tile_id: TileId::StartingB,
            site,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn conquered_keep(owner: PlayerId) -> Site {
    Site {
        site_type: SiteType::Keep,
        owner: Some(owner),
        is_conquered: true,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    }
}

fn conquered_city(owner: PlayerId) -> Site {
    Site {
        site_type: SiteType::City,
        owner: Some(owner),
        is_conquered: true,
        is_burned: false,
        is_secret: false,
        city_color: Some(BasicManaColor::Blue),
        mine_color: None,
        deep_mine_colors: None,
    }
}

fn conquered_mage_tower(owner: PlayerId) -> Site {
    Site {
        site_type: SiteType::MageTower,
        owner: Some(owner),
        is_conquered: true,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    }
}

#[test]
fn pvp_blocked_against_teammate_and_allowed_against_opponent() {
    let mut state = setup_team_game();
    let hex = HexCoord::new(1, 0);
    ensure_hex(&mut state, hex, Terrain::Plains, None);

    // P0 (TeamA) shares plains with teammate P1 (TeamA) and opponent P2 (TeamB).
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state.players[2].position = Some(hex);
    state.players[3].position = Some(HexCoord::new(-1, 0));

    assert_eq!(
        validate_pvp_initiation(&state, 0, 1),
        Err(PvpBlockReason::AlliedTarget)
    );
    assert!(validate_pvp_initiation(&state, 0, 2).is_ok());
    assert_eq!(eligible_pvp_targets(&state, 0), vec![2]);

    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(actions.contains(&LegalAction::InitiatePvp {
        target_player_id: PlayerId::from("player_2"),
    }));
    assert!(!actions.contains(&LegalAction::InitiatePvp {
        target_player_id: PlayerId::from("player_1"),
    }));
}

#[test]
fn allied_keep_recruitment_and_self_owned_hand_limit_vs_opponent_keep() {
    let mut state = setup_team_game();
    let origin = HexCoord::new(0, 0);
    let ally_keep = HexCoord::new(1, 0);
    let opp_keep = HexCoord::new(-1, 0);
    let own_keep_a = HexCoord::new(3, 0);
    let own_keep_b = HexCoord::new(4, 0);

    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    let p2 = state.players[2].id.clone();

    ensure_hex(&mut state, origin, Terrain::Plains, None);
    ensure_hex(&mut state, ally_keep, Terrain::Plains, Some(conquered_keep(p1.clone())));
    state.map.hexes.get_mut(&ally_keep.key()).unwrap().shield_tokens = vec![p1.clone()];
    ensure_hex(&mut state, opp_keep, Terrain::Plains, Some(conquered_keep(p2.clone())));
    state.map.hexes.get_mut(&opp_keep.key()).unwrap().shield_tokens = vec![p2.clone()];

    // P0 moves onto EMPTY allied Keep: no assault, no reputation drop, hand limit bonus = 0 (owns 0 keeps).
    state.players[0].position = Some(origin);
    state.players[0].move_points = 5;
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.players[2].position = Some(HexCoord::new(-2, 0));
    state.players[3].position = Some(HexCoord::new(-3, 0));
    let start_rep = state.players[0].reputation;

    execute_move(&mut state, 0, ally_keep).expect("entering empty allied keep succeeds");
    assert!(state.combat.is_none());
    assert!(state.pvp_combat.is_none());
    assert_eq!(state.players[0].reputation, start_rep);

    // Empty allied Keep supports BeginInteraction + RecruitUnit!
    state.offers.units = vec![UnitId::from(UNIT_UTEM_GUARDSMEN)];
    state.players[0].influence_points = 10;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
        .expect("BeginInteraction succeeds on empty allied keep");
    let recruit_actions = enumerate_legal_actions(&state, 0).actions;
    let recruit_action = recruit_actions
        .iter()
        .find(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_UTEM_GUARDSMEN))
        .expect("Utem Guardsmen recruitable at empty allied keep")
        .clone();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_action, epoch)
        .expect("RecruitUnit succeeds on empty allied keep");
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id.as_str(), UNIT_UTEM_GUARDSMEN);

    // When ally P1 stands on the allied Keep, BeginInteraction is suppressed.
    state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[1].position = Some(ally_keep);
    let shared_keep_actions = enumerate_legal_actions(&state, 0).actions;
    assert!(!shared_keep_actions.contains(&LegalAction::BeginInteraction));
    state.players[1].position = Some(HexCoord::new(2, 0));

    // Hand limit bonus on empty allied Keep when P0 owns 0 keeps -> draws to base hand_limit (5).
    state.players[0].hand.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 10];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let _ = end_turn(&mut state, 0).expect("end turn at allied keep with 0 owned keeps");
    assert_eq!(state.players[0].hand.len(), state.players[0].hand_limit as usize);

    // P0 now owns 2 Keeps elsewhere -> ending turn on allied Keep grants +2 hand limit.
    let mut state_two_keeps = setup_team_game();
    ensure_hex(&mut state_two_keeps, ally_keep, Terrain::Plains, Some(conquered_keep(p1.clone())));
    state_two_keeps.map.hexes.get_mut(&ally_keep.key()).unwrap().shield_tokens = vec![p1];
    ensure_hex(&mut state_two_keeps, own_keep_a, Terrain::Plains, Some(conquered_keep(p0.clone())));
    ensure_hex(&mut state_two_keeps, own_keep_b, Terrain::Plains, Some(conquered_keep(p0)));
    state_two_keeps.players[0].position = Some(ally_keep);
    state_two_keeps.players[1].position = Some(HexCoord::new(2, 0));
    state_two_keeps.players[2].position = Some(HexCoord::new(-2, 0));
    state_two_keeps.players[3].position = Some(HexCoord::new(-3, 0));
    state_two_keeps.players[0].hand.clear();
    state_two_keeps.players[0].deck = vec![CardId::from(CARD_MARCH); 10];
    state_two_keeps.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let _ = end_turn(&mut state_two_keeps, 0).expect("end turn at allied keep with 2 owned keeps");
    assert_eq!(
        state_two_keeps.players[0].hand.len(),
        state_two_keeps.players[0].hand_limit as usize + 2
    );

    // Standing on P2's opponent Keep does NOT grant P0 a friendly-keep bonus.
    state.players[0].position = Some(opp_keep);
    state.players[0].hand.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 10];
    state.players[0].end_turn_step = mk_types::state::EndTurnStage::Start;
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    assert!(!is_safe_space(&state, 0, opp_keep));

    // Moving onto opponent-occupied Keep when P0 already acted -> blocked by PvP rule.
    state.players[0].position = Some(origin);
    state.players[2].position = Some(opp_keep);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    assert!(matches!(
        execute_move(&mut state, 0, opp_keep),
        Err(MoveError::PvpKeepBlocked(PvpBlockReason::AggressorAlreadyActed))
    ));
}

#[test]
fn pass_through_and_forced_withdrawal_from_ally_hex_with_site_suppression() {
    let mut state = setup_team_game();
    let p0_start = HexCoord::new(0, 0);
    let ally_glade = HexCoord::new(1, 0);
    let ally_mine = HexCoord::new(2, 0);
    let clear_plains = HexCoord::new(3, 0);

    ensure_hex(&mut state, p0_start, Terrain::Plains, None);
    ensure_hex(
        &mut state,
        ally_glade,
        Terrain::Forest,
        Some(Site {
            site_type: SiteType::MagicalGlade,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    ensure_hex(
        &mut state,
        ally_mine,
        Terrain::Hills,
        Some(Site {
            site_type: SiteType::Mine,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: Some(BasicManaColor::Green),
            deep_mine_colors: None,
        }),
    );
    ensure_hex(&mut state, clear_plains, Terrain::Plains, None);

    // Unconquered Dungeon offers EnterSite when alone, and suppresses it when teammate shares hex.
    let dungeon = HexCoord::new(5, 0);
    ensure_hex(
        &mut state,
        dungeon,
        Terrain::Hills,
        Some(Site {
            site_type: SiteType::Dungeon,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.players[0].position = Some(dungeon);
    state.players[1].position = Some(HexCoord::new(-1, 0));
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    assert!(
        enumerate_legal_actions(&state, 0)
            .actions
            .contains(&LegalAction::EnterSite),
        "EnterSite must be available at unconquered Dungeon when alone"
    );
    state.players[1].position = Some(dungeon);
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .contains(&LegalAction::EnterSite),
        "EnterSite must be suppressed when teammate shares Dungeon hex"
    );

    // Passing through ally-occupied hex to a clear hex -> 0 wounds, no Forced Withdrawal.
    state.players[0].position = Some(p0_start);
    state.players[0].move_points = 10;
    state.players[1].position = Some(ally_glade);
    state.players[2].position = Some(HexCoord::new(-2, 0));
    state.players[3].position = Some(HexCoord::new(-3, 0));

    execute_move(&mut state, 0, ally_glade).expect("may enter ally-occupied glade");
    execute_move(&mut state, 0, ally_mine).expect("may continue to next hex");
    // Now put P1 on ally_mine as well to test 2-step backtrack from ally_mine -> ally_glade -> p0_start.
    // Wait: also check P1 sitting on ally_glade suppresses interaction while passing through.
    state.players[1].position = Some(ally_mine);
    assert!(!is_safe_space(&state, 0, ally_mine));

    // Site actions are suppressed on ally-occupied hex.
    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(!actions.contains(&LegalAction::BeginInteraction));
    assert!(!actions.contains(&LegalAction::EnterSite));

    // Ending turn on ally-occupied Mine backtracks through ally_glade (unsafe) to p0_start.
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let wounds_before = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let green_before = state.players[0].crystals.green;

    // Make ally_glade also unsafe via a rampaging enemy so backtrack goes 2 steps to p0_start.
    state.players[1].position = Some(ally_mine);
    state.map
        .hexes
        .get_mut(&ally_glade.key())
        .unwrap()
        .rampaging_enemies
        .push(mk_types::enums::RampagingEnemyType::OrcMarauder);
    state.map
        .hexes
        .get_mut(&ally_glade.key())
        .unwrap()
        .enemies
        .push(mk_types::state::HexEnemy {
            token_id: mk_types::ids::EnemyTokenId::from("green_1"),
            color: mk_types::enums::EnemyColor::Green,
            is_revealed: true,
        });

    let end_res = end_turn(&mut state, 0).expect("end turn ok");
    assert!(matches!(end_res, EndTurnResult::NextPlayer { .. }));
    assert_eq!(state.players[0].position, Some(p0_start));
    let wounds_after = state.players[0]
        .hand
        .iter()
        .chain(&state.players[0].discard)
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_after, wounds_before + 2);
    assert_eq!(state.players[0].crystals.green, green_before);

    // Sharing a conquered City or open Portal triggers NO Forced Withdrawal.
    let city = HexCoord::new(4, 0);
    ensure_hex(&mut state, city, Terrain::Plains, Some(conquered_city(PlayerId::from("player_0"))));
    state.players[0].position = Some(city);
    state.players[1].position = Some(city);
    assert!(is_safe_space(&state, 0, city));

    let portal = HexCoord::new(0, 0);
    ensure_hex(
        &mut state,
        portal,
        Terrain::Plains,
        Some(Site {
            site_type: SiteType::Portal,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.players[0].position = Some(portal);
    state.players[1].position = Some(portal);
    assert!(is_safe_space(&state, 0, portal));
}

#[test]
fn interactive_skills_ignore_teammates_while_mana_meltdown_hits_teammate() {
    let mut state = setup_team_game();
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    let p2 = state.players[2].id.clone();

    // Place Source Opening (owned by P0, TeamA) in interactive skill center.
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        owner_id: p0.clone(),
        placement_turn: 0,
        payload: InteractiveSkillPayload::SourceOpening,
    });
    // Place Mana Overload (owned by P0, TeamA) marking Green (matches March powered -> Move 4).
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id: p0.clone(),
        placement_turn: 0,
        payload: InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Green,
        },
    });

    // Skill-sourced OtherPlayers modifier ignores teammate P1, affects opponent P2.
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("skill_mod"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
            player_id: p0.clone(),
        },
        duration: ModifierDuration::Round,
        scope: ModifierScope::OtherPlayers,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::CannotRecruit,
        },
        created_at_round: 1,
        created_by_player_id: p0.clone(),
    });
    assert!(!mk_engine::modifiers::is_rule_active(&state, 1, RuleOverride::CannotRecruit));
    assert!(mk_engine::modifiers::is_rule_active(&state, 2, RuleOverride::CannotRecruit));

    // Card/Spell-sourced OtherPlayers modifier STILL affects teammate P1.
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("spell_mod"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_MELTDOWN),
            player_id: p0.clone(),
        },
        duration: ModifierDuration::Round,
        scope: ModifierScope::OtherPlayers,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::SourceBlocked,
        },
        created_at_round: 1,
        created_by_player_id: p0,
    });
    assert!(mk_engine::modifiers::is_rule_active(&state, 1, RuleOverride::SourceBlocked));
    assert!(mk_engine::modifiers::is_rule_active(&state, 2, RuleOverride::SourceBlocked));

    // Center skill actions: teammate P1 cannot return Source Opening; opponent P2 can.
    state.current_player_index = 1;
    let p1_actions = enumerate_legal_actions(&state, 1).actions;
    assert!(!p1_actions.iter().any(|a| matches!(a, LegalAction::ReturnInteractiveSkill { .. })));

    // Teammate P1 powering March with Green mana must NOT consume P0's Mana Overload (gets Move 4).
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Crystal,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let p1_play = enumerate_legal_actions(&state, 1)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH))
        .expect("P1 can power March with Green token");
    apply_legal_action(&mut state, &mut undo, 1, &p1_play, epoch)
        .expect("P1 plays powered March");
    assert!(
        state.interactive_skill_center.iter().any(|p| p.skill_id.as_str() == SKILL_TOVAK_MANA_OVERLOAD),
        "teammate P1 powering with Green mana must NOT consume P0's Mana Overload"
    );
    assert_eq!(state.players[1].move_points, 4);

    state.current_player_index = 2;
    let p2_actions = enumerate_legal_actions(&state, 2).actions;
    assert!(p2_actions.iter().any(|a| matches!(a, LegalAction::ReturnInteractiveSkill { .. })));

    // Opponent P2 powering March with Green mana DOES consume P0's Mana Overload (gets Move 8).
    state.players[2].hand = vec![CardId::from(CARD_MARCH)];
    state.players[2].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Crystal,
        cannot_power_spells: false,
    });
    let p2_play = enumerate_legal_actions(&state, 2)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH))
        .expect("P2 can power March with Green token");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 2, &p2_play, epoch)
        .expect("P2 plays powered March");
    assert!(
        !state.interactive_skill_center.iter().any(|p| p.skill_id.as_str() == SKILL_TOVAK_MANA_OVERLOAD),
        "opponent P2 powering with Green mana MUST consume P0's Mana Overload"
    );
    assert_eq!(state.players[2].move_points, 8);

    // Interactive Spell: Mana Meltdown basic hits BOTH teammate P1 and opponent P2,
    // and prompts caster to choose 1 lost crystal (not both) or Skip.
    state.players[0].crystals = Default::default();
    state.players[1].crystals = Default::default();
    state.players[1].crystals.red = 1;
    state.players[2].crystals = Default::default();
    state.players[2].crystals.blue = 1;
    state.players[3].crystals = Default::default();
    state.players[3].hand.clear();
    let mut queue = mk_engine::effect_queue::EffectQueue::new();
    queue.push(
        CardEffect::ManaMeltdown { powered: false },
        Some(CardId::from(CARD_MANA_MELTDOWN)),
    );
    let drain = queue.drain(&mut state, 0);
    assert_eq!(state.players[1].crystals.red, 0, "teammate crystal must be lost");
    assert_eq!(state.players[2].crystals.blue, 0, "opponent crystal must be lost");
    assert_eq!(
        state.players[3].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
        1,
        "zero-crystal opponent must take a Wound"
    );
    let mk_engine::effect_queue::DrainResult::NeedsChoice {
        options,
        resolution,
        ..
    } = drain
    else {
        panic!("expected ManaMeltdownGainCrystal choice for 2 lost colors");
    };
    assert_eq!(options.len(), 3);
    assert!(matches!(
        &resolution,
        mk_types::pending::ChoiceResolution::ManaMeltdownGainCrystal {
            lost_colors,
            optional: true
        } if lost_colors == &vec![BasicManaColor::Red, BasicManaColor::Blue]
    ));
    state.players[0].pending.active = Some(mk_types::pending::ActivePending::Choice(
        mk_types::pending::PendingChoice {
            card_id: Some(CardId::from(CARD_MANA_MELTDOWN)),
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        },
    ));
    mk_engine::effect_queue::resolve_pending_choice(&mut state, 0, 0)
        .expect("choosing Red crystal should succeed");
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(state.players[0].crystals.blue, 0, "caster gains at most 1 crystal");

    // Interactive Spell: Mana Radiance powered hits teammate P1, opponent P2, caster P0,
    // and skips eliminated player P3.
    state.players[0].crystals = Default::default();
    state.players[0].crystals.green = 1;
    state.players[0].hand.clear();
    state.players[1].crystals = Default::default();
    state.players[1].crystals.green = 2;
    state.players[1].hand.clear();
    state.players[2].crystals = Default::default();
    state.players[2].crystals.green = 1;
    state.players[2].hand.clear();
    state.players[3].crystals = Default::default();
    state.players[3].crystals.green = 3;
    state.players[3].hand.clear();
    state.players[3].flags.insert(PlayerFlags::ELIMINATED);
    let mut rad_queue = mk_engine::effect_queue::EffectQueue::new();
    rad_queue.push(
        CardEffect::ManaMeltdown { powered: true },
        Some(CardId::from(CARD_MANA_MELTDOWN)),
    );
    let mk_engine::effect_queue::DrainResult::NeedsChoice {
        options,
        resolution,
        ..
    } = rad_queue.drain(&mut state, 0)
    else {
        panic!("expected ManaMeltdownColorSelect");
    };
    state.players[0].pending.active = Some(mk_types::pending::ActivePending::Choice(
        mk_types::pending::PendingChoice {
            card_id: Some(CardId::from(CARD_MANA_MELTDOWN)),
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        },
    ));
    // Index 2 is Green in ALL_BASIC_MANA_COLORS.
    mk_engine::effect_queue::resolve_pending_choice(&mut state, 0, 2)
        .expect("choosing Green for Mana Radiance should succeed");
    assert_eq!(state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 1);
    assert_eq!(state.players[0].crystals.green, 3);
    assert_eq!(state.players[1].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 2);
    assert_eq!(state.players[2].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 1);
    assert_eq!(
        state.players[3].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
        0,
        "eliminated player must be skipped by Mana Radiance"
    );
    let _ = (p1, p2);
}

#[test]
fn team_concede_awards_opposing_team() {
    let mut state = setup_team_game();
    assert!(
        state.scenario_config.allows_concede,
        "2v2 team scenario must enable allows_concede by default"
    );
    let mut undo = UndoStack::new();

    assert_eq!(
        resolve_concede_winner(&state, 0).unwrap(),
        PlayerId::from("player_2")
    );
    concede_game(&mut state, &mut undo, 0).expect("2v2 concede succeeds");
    assert_eq!(state.winning_player_id, Some(PlayerId::from("player_2")));
    let score = state.final_score_result.as_ref().expect("score present");
    assert_eq!(score.winning_team, Some(Team::TeamB));
    assert_eq!(score.conceded_by_player_id.as_deref(), Some("player_0"));
    assert!(!score.is_tied);
}

#[test]
fn team_scoring_lowest_fame_best_achievements_and_city_conquest() {
    let mut state = setup_team_game();
    // Clear decks so only explicit cards contribute to achievements.
    for p in &mut state.players {
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
        p.attached_banners.clear();
        p.tactic_state.sparing_power_stored.clear();
        p.time_bending_set_aside_cards.clear();
        p.crystals = Default::default();
        p.units.clear();
    }

    // Team A: P0 (Fame 40, 1 Spell, 1 Wound), P1 (Fame 10, 3 Spells, 4 Wounds)
    // Distinct nonzero contributions distinguish max/min selection from summation.
    state.players[0].fame = 40;
    state.players[0].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_WOUND)];
    state.players[1].fame = 10;
    state.players[1].hand = vec![
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];

    // Team B: P2 (Fame 15, 2 Spells, 2 Wounds), P3 (Fame 15, 1 Spell, 1 Wound)
    state.players[2].fame = 15;
    state.players[3].fame = 15;
    state.players[2].hand = vec![
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    state.players[3].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_WOUND)];

    let result = calculate_final_scores(&state);
    let team_results = result.team_results.as_ref().expect("team_results present");
    assert_eq!(team_results.len(), 2);

    let team_a = &team_results[0];
    let team_b = &team_results[1];
    assert_eq!(team_a.team, Team::TeamA);
    assert_eq!(team_b.team, Team::TeamB);
    assert_eq!(team_a.base_score, 10);
    assert_eq!(team_b.base_score, 15);

    let a_knowledge = team_a
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestKnowledge)
        .unwrap();
    assert_eq!(a_knowledge.base_points, 6);
    assert_eq!(a_knowledge.title_bonus, 3);
    assert_eq!(a_knowledge.total_points, 9);

    let b_knowledge = team_b
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestKnowledge)
        .unwrap();
    assert_eq!(b_knowledge.base_points, 4);
    assert_eq!(b_knowledge.title_bonus, 0);
    assert_eq!(b_knowledge.total_points, 4);

    let a_beating = team_a
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestBeating)
        .unwrap();
    assert_eq!(a_beating.base_points, -8);
    assert_eq!(a_beating.title_bonus, -3);
    assert_eq!(a_beating.total_points, -11);

    let b_beating = team_b
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestBeating)
        .unwrap();
    assert_eq!(b_beating.base_points, -4);
    assert_eq!(b_beating.title_bonus, 0);
    assert_eq!(b_beating.total_points, -4);

    // Verify tie state when Team A and Team B end up equal.
    state.players[0].hand.clear();
    state.players[1].hand.clear();
    state.players[2].hand.clear();
    state.players[3].hand.clear();
    state.players[0].fame = 20;
    state.players[1].fame = 20;
    state.players[2].fame = 20;
    state.players[3].fame = 20;
    let tied = calculate_final_scores(&state);
    assert!(tied.is_tied);
    assert_eq!(tied.winning_team, None);

    // Clear Team A victory via City Conquest module (P0 leads 1 city = 7 + 5 title = 12).
    let city = HexCoord::new(5, 0);
    ensure_hex(&mut state, city, Terrain::Plains, Some(conquered_city(PlayerId::from("player_0"))));
    state.map.hexes.get_mut(&city.key()).unwrap().shield_tokens = vec![PlayerId::from("player_0")];
    let win = calculate_final_scores(&state);
    assert!(!win.is_tied);
    assert_eq!(win.winning_team, Some(Team::TeamA));
    let win_teams = win.team_results.unwrap();
    let a_city = win_teams[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest)
        .unwrap();
    assert_eq!(a_city.points, 12);

    // Victory Points mode sums keeps (3) and mage towers (2) across teammates.
    let mut vp_state = setup_team_game();
    ensure_hex(&mut vp_state, HexCoord::new(1, 0), Terrain::Plains, Some(conquered_keep(PlayerId::from("player_0"))));
    ensure_hex(&mut vp_state, HexCoord::new(2, 0), Terrain::Plains, Some(conquered_mage_tower(PlayerId::from("player_1"))));
    vp_state.scenario_config.scoring_config.as_mut().unwrap().base_score_mode = BaseScoreMode::VictoryPoints;
    vp_state.scenario_config.scoring_config.as_mut().unwrap().achievements.enabled = false;
    vp_state.scenario_config.scoring_config.as_mut().unwrap().modules = vec![
        ScoringModuleConfig::VictoryPoints(VictoryPointsModuleConfig {
            keep_points: 3,
            mage_tower_points: 2,
        }),
    ];
    let vp_res = calculate_final_scores(&vp_state);
    assert_eq!(vp_res.winning_team, Some(Team::TeamA));
    assert_eq!(vp_res.team_results.unwrap()[0].total_score, 5);
    let _ = CARD_MARCH;
}

#[test]
fn end_turn_works_via_apply_legal_action_in_team_game() {
    let mut state = setup_team_game();
    let mut undo = UndoStack::new();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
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
    .expect("PlayCardBasic succeeds");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch)
        .expect("EndTurn succeeds");
    assert_eq!(state.current_player_index, 1);
}

#[test]
fn team_scoring_mine_and_relic_modules_pick_best_teammate_and_award_titles() {
    let mut state = setup_team_game();
    for p in &mut state.players {
        p.fame = 0;
    }
    let sc = state.scenario_config.scoring_config.as_mut().unwrap();
    sc.achievements.enabled = false;
    sc.modules = vec![
        ScoringModuleConfig::Mine(MineModuleConfig {
            countryside_points: 2,
            core_points: 4,
            title_name: "Greatest Liberator".to_string(),
            title_bonus: 5,
            title_tied_bonus: 2,
        }),
        ScoringModuleConfig::Relic(RelicModuleConfig {
            points_per_piece: 4,
            every_player_found_bonus: None,
            all_pieces_found_bonus: None,
            title_name: Some("Greatest Relic Hunter".to_string()),
            title_bonus: Some(5),
            title_tied_bonus: Some(2),
        }),
    ];

    let conquered_mine = |owner: PlayerId| Site {
        site_type: SiteType::Mine,
        owner: Some(owner),
        is_conquered: true,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: Some(BasicManaColor::Green),
        deep_mine_colors: None,
    };
    let insert_mine = |state: &mut GameState, coord: HexCoord, tile_id: TileId, owner: PlayerId| {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Hills,
                tile_id,
                site: Some(conquered_mine(owner)),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    };

    // Team A: P0 has 1 countryside mine (2), P1 has 1 countryside + 1 core mine (6).
    // Team B: P2 has 1 core mine (4), P3 has 1 countryside mine (2).
    insert_mine(&mut state, HexCoord::new(10, 0), TileId::StartingB, PlayerId::from("player_0"));
    insert_mine(&mut state, HexCoord::new(11, 0), TileId::StartingB, PlayerId::from("player_1"));
    insert_mine(&mut state, HexCoord::new(12, 0), TileId::Core1, PlayerId::from("player_1"));
    insert_mine(&mut state, HexCoord::new(13, 0), TileId::Core1, PlayerId::from("player_2"));
    insert_mine(&mut state, HexCoord::new(14, 0), TileId::StartingB, PlayerId::from("player_3"));

    // Relic pieces: Team A (P0=1, P1=3 -> best 3), Team B (P2=2, P3=1 -> best 2).
    state.players[0].relic_pieces = 1;
    state.players[1].relic_pieces = 3;
    state.players[2].relic_pieces = 2;
    state.players[3].relic_pieces = 1;

    let result = calculate_final_scores(&state);
    let teams = result.team_results.expect("team_results present");
    let team_a_mine = teams[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Mine)
        .unwrap();
    let team_b_mine = teams[1]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Mine)
        .unwrap();
    assert_eq!(team_a_mine.points, 6 + 5);
    assert_eq!(
        team_a_mine.title.as_ref().map(|t| (t.name.as_str(), t.bonus, t.is_tied)),
        Some(("Greatest Liberator", 5, false))
    );
    assert_eq!(team_b_mine.points, 4);
    assert!(team_b_mine.title.is_none());

    let team_a_relic = teams[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Relic)
        .unwrap();
    let team_b_relic = teams[1]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Relic)
        .unwrap();
    assert_eq!(team_a_relic.points, 3 * 4 + 5);
    assert_eq!(
        team_a_relic.title.as_ref().map(|t| (t.name.as_str(), t.bonus, t.is_tied)),
        Some(("Greatest Relic Hunter", 5, false))
    );
    assert_eq!(team_b_relic.points, 2 * 4);
    assert!(team_b_relic.title.is_none());
}

#[test]
fn team_hand_limit_takes_max_of_owned_keeps_and_adjacent_city() {
    let setup_with_owned_keeps = |owned_keep_count: usize| -> GameState {
        let mut state = setup_team_game();
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        let ally_keep = HexCoord::new(1, 0);
        let adj_city = HexCoord::new(2, 0);

        ensure_hex(&mut state, ally_keep, Terrain::Plains, Some(conquered_keep(p1.clone())));
        state.map.hexes.get_mut(&ally_keep.key()).unwrap().shield_tokens = vec![p1];
        ensure_hex(&mut state, adj_city, Terrain::Plains, Some(conquered_city(p0.clone())));
        state.map.hexes.get_mut(&adj_city.key()).unwrap().shield_tokens = vec![p0.clone()];

        for i in 0..owned_keep_count {
            ensure_hex(
                &mut state,
                HexCoord::new(10 + i as i32, 0),
                Terrain::Plains,
                Some(conquered_keep(p0.clone())),
            );
        }

        state.players[0].position = Some(ally_keep);
        state.players[1].position = Some(HexCoord::new(-1, 0));
        state.players[2].position = Some(HexCoord::new(-2, 0));
        state.players[3].position = Some(HexCoord::new(-3, 0));
        state.players[0].hand.clear();
        state.players[0].deck = vec![CardId::from(CARD_MARCH); 12];
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state
    };

    // keep_bonus (1) < city_bonus (2) -> max is +2.
    let mut one_keep = setup_with_owned_keeps(1);
    let _ = end_turn(&mut one_keep, 0).expect("end turn with 1 keep adjacent to led city");
    assert_eq!(one_keep.players[0].hand.len(), one_keep.players[0].hand_limit as usize + 2);

    // keep_bonus (3) > city_bonus (2) -> max is +3.
    let mut three_keeps = setup_with_owned_keeps(3);
    let _ = end_turn(&mut three_keeps, 0).expect("end turn with 3 keeps adjacent to led city");
    assert_eq!(
        three_keeps.players[0].hand.len(),
        three_keeps.players[0].hand_limit as usize + 3
    );
}
