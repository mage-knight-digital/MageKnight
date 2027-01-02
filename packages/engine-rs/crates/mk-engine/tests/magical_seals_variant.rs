use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::levels::LEVEL_THRESHOLDS;
use mk_data::scenarios::{
    blitz_conquest_2p, first_reconnaissance, first_reconnaissance_2p, full_conquest_2p,
    SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_FIRST_RECONNAISSANCE_2P,
    SCENARIO_FULL_CONQUEST_2P,
};
use mk_engine::action_pipeline::{apply_legal_action, ApplyError, ApplyResult};
use mk_engine::client_state::to_client_state;
use mk_engine::fame::{award_fame, fame_cap, init_magical_seals, lowest_blocking_seal};
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    CombatContext, CombatPhase, CombatType, Hero, MagicalSealsVariant, ManaColor, RoundPhase,
    SiteType, TimeOfDay,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{CombatInstanceId, EnemyId, EnemyTokenId, ModifierId, SkillId, SourceDieId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};
use mk_types::rng::RngState;
use mk_types::state::{
    CombatEnemy, CombatEnemyOrigin, CombatState, CompetitiveVariantsConfig, GameState,
    InteractiveCombatRevealStatus, InteractiveCombatState, MagicalSeal, ManaToken, ManaTokenSource,
    PlayerFlags, Site, SourceDie,
};
use mk_types::ids::PlayerId;

fn setup_mp_with_seals(seed: u32, variant: MagicalSealsVariant) -> GameState {
    let mut cfg = first_reconnaissance_2p();
    cfg.variants = CompetitiveVariantsConfig {
        magical_seals: Some(variant),
        ..Default::default()
    };
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state
}

fn enter_player_turns(state: &mut GameState) {
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(
        mk_data::tactics::TACTIC_GREAT_START,
    ));
    state.players[1].selected_tactic = Some(mk_types::ids::TacticId::from(
        mk_data::tactics::TACTIC_EARLY_BIRD,
    ));
    state.source.dice.clear();
}

fn make_token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

fn make_die(id: &str, color: ManaColor, is_depleted: bool) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted,
        taken_by_player_id: None,
    }
}

fn make_basic_enemy(instance_id: &str, enemy_id: &str, required: bool) -> CombatEnemy {
    let def = mk_data::enemies::get_enemy(enemy_id).expect("enemy def must exist");
    let attack_count = def.attacks.as_slice().len().max(1);
    CombatEnemy {
        instance_id: CombatInstanceId::from(instance_id),
        enemy_id: EnemyId::from(enemy_id),
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest: required,
        summoned_by_instance_id: None,
        is_summoner_hidden: false,
        attacks_blocked: vec![false; attack_count],
        attacks_damage_assigned: vec![false; attack_count],
        attacks_cancelled: vec![false; attack_count],
        origin: CombatEnemyOrigin::MapToken {
            token_id: EnemyTokenId::from(instance_id),
            hex_coord: HexCoord::new(0, 0),
        },
    }
}

fn make_combat_state(
    phase: CombatPhase,
    enemy: CombatEnemy,
    context: CombatContext,
    night_mana_rules: bool,
    coord: HexCoord,
    declared_target: Option<(&str, CombatType)>,
) -> Box<CombatState> {
    let is_fortified = context == CombatContext::OtherPlayerFortifiedSite;
    Box::new(CombatState {
        phase,
        enemies: vec![enemy],
        wounds_this_combat: 0,
        wounds_added_to_hand_this_combat: false,
        fame_gained: 0,
        is_at_fortified_site: is_fortified,
        is_wall_fortified: false,
        wall_fortified_enemy_ids: Default::default(),
        units_allowed: true,
        allowed_unit_instance_id: None,
        maze_path: None,
        night_mana_rules,
        assault_origin: is_fortified.then_some(coord),
        combat_hex_coord: Some(coord),
        all_damage_blocked_this_phase: false,
        discard_enemies_on_failure: false,
        combat_context: context,
        fame_multiplier: 1,
        per_enemy_attack: Default::default(),
        cumbersome_reductions: Default::default(),
        cumbersome_attack_reductions: Default::default(),
        attack_damage_absorbed: Default::default(),
        used_defend: Default::default(),
        defend_bonuses: Default::default(),
        vampiric_armor_bonus: Default::default(),
        paid_thugs_damage_influence: Default::default(),
        paid_thugs_damage_influence_by_player: Default::default(),
        damage_redirects: Default::default(),
        enemy_assignments: None,
        cooperative_participants: Vec::new(),
        active_cooperative_participant_idx: None,
        paid_heroes_assault_influence: false,
        declared_attack_targets: declared_target
            .map(|(id, _)| vec![CombatInstanceId::from(id)]),
        declared_attack_type: declared_target.map(|(_, ty)| ty),
        has_paralyze_damage_to_hero: false,
        wounds_to_hand_by_player: Default::default(),
        non_enemy_wounds_to_hand_pre_attack: Default::default(),
        phase_defeats: 0,
        city_color: None,
        secondary_city_color: None,
        defeat_order: Vec::new(),
        faction_leader_attacked_in_phase: Default::default(),
        exhausted_leader_ids: Default::default(),
        interactive_combat: None,
    })
}

fn apply_action(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Result<ApplyResult, ApplyError> {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch)
}

#[test]
fn mild_and_heavy_setup_are_deterministic_and_match_level_thresholds() {
    let mut rng_a = RngState::new(42);
    let mut rng_b = RngState::new(42);
    let mild_a = init_magical_seals(Some(MagicalSealsVariant::Mild), &mut rng_a);
    let mild_b = init_magical_seals(Some(MagicalSealsVariant::Mild), &mut rng_b);
    assert_eq!(mild_a, mild_b);
    assert_eq!(
        mild_a.iter().map(|s| s.row).collect::<Vec<_>>(),
        vec![3, 5, 7, 9]
    );
    for seal in &mild_a {
        assert_eq!(seal.threshold, LEVEL_THRESHOLDS[(seal.row - 1) as usize]);
        assert!(seal.color.is_basic());
    }
    let mut mild_colors = mild_a.iter().map(|s| s.color).collect::<Vec<_>>();
    mild_colors.sort();
    assert_eq!(
        mild_colors,
        vec![
            ManaColor::Red,
            ManaColor::Blue,
            ManaColor::Green,
            ManaColor::White
        ]
    );

    let mut rng_h = RngState::new(99);
    let heavy = init_magical_seals(Some(MagicalSealsVariant::Heavy), &mut rng_h);
    assert_eq!(heavy.len(), 9);
    assert_eq!(
        heavy[0],
        MagicalSeal {
            row: 2,
            threshold: LEVEL_THRESHOLDS[1],
            color: ManaColor::Gold,
        }
    );
    assert_eq!(
        heavy.iter().map(|s| s.row).collect::<Vec<_>>(),
        vec![2, 3, 4, 5, 6, 7, 8, 9, 10]
    );
    for seal in &heavy[1..] {
        assert_eq!(seal.threshold, LEVEL_THRESHOLDS[(seal.row - 1) as usize]);
        assert!(seal.color.is_basic());
    }
    let mut basic_colors = heavy[1..].iter().map(|s| s.color).collect::<Vec<_>>();
    basic_colors.sort();
    assert_eq!(
        basic_colors,
        vec![
            ManaColor::Red,
            ManaColor::Red,
            ManaColor::Blue,
            ManaColor::Blue,
            ManaColor::Green,
            ManaColor::Green,
            ManaColor::White,
            ManaColor::White,
        ]
    );

    // None variant must not consume RNG or emit seals.
    let baseline = create_multiplayer_game(
        123,
        &[Hero::Arythea, Hero::Tovak],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    let mut explicit_none_cfg = first_reconnaissance_2p();
    explicit_none_cfg.variants = CompetitiveVariantsConfig {
        magical_seals: None,
        ..Default::default()
    };
    let explicit_none = create_multiplayer_game(
        123,
        &[Hero::Arythea, Hero::Tovak],
        explicit_none_cfg,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    assert!(baseline.magical_seals.is_empty());
    assert_eq!(baseline.rng, explicit_none.rng);
}

#[test]
fn setup_clamps_starting_fame_to_lowest_seal_cap() {
    let mut cfg = first_reconnaissance();
    cfg.starting_fame = 12;
    cfg.variants = CompetitiveVariantsConfig {
        magical_seals: Some(MagicalSealsVariant::Mild),
        ..Default::default()
    };
    let state =
        create_solo_game_with_scenario(7, Hero::Tovak, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    // Mild starts with Row 3 seal (threshold 8, cap 7).
    assert_eq!(fame_cap(&state), Some(7));
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.players[0].level, 2);
}

#[test]
fn excess_fame_above_seal_is_discarded_and_never_restored_on_unlock() {
    let mut state = setup_mp_with_seals(11, MagicalSealsVariant::Mild);
    enter_player_turns(&mut state);
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2], // 8 -> cap 7
        color: ManaColor::Red,
    }];
    state.players[0].fame = 6;
    state.players[0].pure_mana.push(make_token(ManaColor::Red));
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;

    let enemy_id = mk_data::enemies::ENEMY_FREEZERS;
    let enemy_fame = mk_data::enemies::get_enemy(enemy_id).unwrap().fame;
    assert!(enemy_fame >= 5, "fixture enemy must grant >= 5 fame");

    state.combat = Some(make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("e0", enemy_id, false),
        CombatContext::Standard,
        false,
        HexCoord::new(0, 0),
        Some(("e0", CombatType::Melee)),
    ));

    let mut undo = UndoStack::new();
    let res = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 1);
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::AttackResolved { fame_gained: 1, .. }
    )));
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::FameGained { amount: 1, .. }
    )));
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::EnemyDefeated {
            fame_gained: Some(1),
            ..
        }
    )));

    // Breaking the Row-3 seal in the same turn must not refund discarded excess Fame.
    let break_res = apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: ManaColor::Red,
        },
    )
    .unwrap();
    assert!(state.magical_seals.is_empty());
    assert_eq!(state.players[0].fame, 7);
    assert!(break_res.events.iter().any(|e| matches!(
        e,
        GameEvent::MagicalSealRemoved {
            row: 3,
            mana_color: ManaColor::Red,
            ..
        }
    )));
}

#[test]
fn gold_seal_direct_source_and_day_night_dungeon_rules() {
    let mut state = setup_mp_with_seals(19, MagicalSealsVariant::Heavy);
    enter_player_turns(&mut state);
    state.time_of_day = TimeOfDay::Day;
    state.source.dice = vec![make_die("gold_0", ManaColor::Gold, false)];

    let seal_actions: Vec<_> = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    // Must emit ONLY Gold (never 5 redundant copies using Gold as wild).
    assert_eq!(
        seal_actions,
        vec![LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Gold,
        }]
    );

    // Direct bypass attempt with Red while only owning Gold must fail.
    let mut bypass_undo = UndoStack::new();
    let err = apply_action(
        &mut state,
        &mut bypass_undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Red,
        },
    );
    assert!(matches!(err, Err(ApplyError::InternalError(_))));

    // Night outside Dungeon: Gold token disallowed, Black token allowed.
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].pure_mana = vec![make_token(ManaColor::Gold), make_token(ManaColor::Black)];
    let night_actions: Vec<_> = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        night_actions,
        vec![LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Black,
        }]
    );

    // Day inside Dungeon/Tomb (night_mana_rules == true): Black allowed, Gold disallowed.
    state.time_of_day = TimeOfDay::Day;
    state.combat = Some(make_combat_state(
        CombatPhase::Block,
        make_basic_enemy("e0", ENEMY_PROWLERS, false),
        CombatContext::Standard,
        true,
        HexCoord::new(0, 0),
        None,
    ));
    let dungeon_actions: Vec<_> = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        dungeon_actions,
        vec![LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Black,
        }]
    );

    // With AllowGoldAtNight override, Gold becomes legal again in Dungeon combat.
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mod_allow_gold"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_ARYTHEA_INVOCATION),
            player_id: PlayerId::from("player_0"),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::AllowGoldAtNight,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from("player_0"),
    });
    let override_actions: Vec<_> = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        override_actions,
        vec![
            LegalAction::RemoveMagicalSeal {
                row: 2,
                mana_color: ManaColor::Gold,
            },
            LegalAction::RemoveMagicalSeal {
                row: 2,
                mana_color: ManaColor::Black,
            },
        ]
    );
}

#[test]
fn basic_seal_payment_lowest_only_free_action_source_die_and_undo() {
    let mut state = setup_mp_with_seals(5, MagicalSealsVariant::Mild);
    enter_player_turns(&mut state);
    state.time_of_day = TimeOfDay::Day;
    state.magical_seals = vec![
        MagicalSeal {
            row: 3,
            threshold: LEVEL_THRESHOLDS[2],
            color: ManaColor::Blue,
        },
        MagicalSeal {
            row: 5,
            threshold: LEVEL_THRESHOLDS[4],
            color: ManaColor::Red,
        },
    ];
    state.players[0].pure_mana.push(make_token(ManaColor::Red));
    state.source.dice = vec![make_die("d_gold", ManaColor::Gold, false)];

    let mut undo = UndoStack::new();
    // Higher seal (row 5) cannot be removed while row 3 remains.
    assert!(apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 5,
            mana_color: ManaColor::Red,
        },
    )
    .is_err());

    // Gold die can pay for basic Blue seal during Day; consumes 1 Source die allowance
    // and leaves HAS_TAKEN_ACTION_THIS_TURN / PLAYED_CARD_FROM_HAND_THIS_TURN untouched.
    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: ManaColor::Blue,
        },
    )
    .unwrap();
    assert_eq!(lowest_blocking_seal(&state).map(|s| s.row), Some(5));
    assert!(state
        .source
        .dice
        .iter()
        .any(|d| d.id.as_str() == "d_gold" && d.taken_by_player_id.is_some()));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));

    // Client projection exposes remaining seals.
    let client = to_client_state(&state, &PlayerId::from("player_0"));
    assert_eq!(client.magical_seals.len(), 1);
    assert_eq!(client.magical_seals[0].row, 5);

    // Undo restores both the removed seal and the spent Source die.
    assert!(undo.can_undo());
    apply_action(&mut state, &mut undo, 0, &LegalAction::Undo).unwrap();
    assert_eq!(lowest_blocking_seal(&state).map(|s| s.row), Some(3));
    assert!(state
        .source
        .dice
        .iter()
        .any(|d| d.id.as_str() == "d_gold" && d.taken_by_player_id.is_none()));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));

    // When the shared Source die budget is already spent, the Source cannot pay for a seal.
    state.players[0]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    assert!(matches!(
        apply_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RemoveMagicalSeal {
                row: 3,
                mana_color: ManaColor::Blue,
            },
        ),
        Err(ApplyError::InternalError(_))
    ));
}

#[test]
fn seal_removal_blocked_during_assign_damage_resting_and_pending_choices() {
    let mut state = setup_mp_with_seals(21, MagicalSealsVariant::Heavy);
    enter_player_turns(&mut state);
    state.players[0].crystals.red = 1;

    // Resting blocks seal removal.
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    state.players[0].flags.remove(PlayerFlags::IS_RESTING);

    // Active pending choice blocks seal removal.
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![mk_types::effect::CardEffect::GainMove { amount: 1 }],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    state.players[0].pending.active = None;

    // AssignDamage combat phase blocks seal removal.
    state.combat = Some(make_combat_state(
        CombatPhase::AssignDamage,
        make_basic_enemy("e0", ENEMY_PROWLERS, false),
        CombatContext::Standard,
        false,
        HexCoord::new(0, 0),
        None,
    ));
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));

    // TacticsSelection blocks seal removal.
    state.combat = None;
    state.round_phase = RoundPhase::TacticsSelection;
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));

    // Out-of-turn player cannot act (enumeration AND direct execution).
    // Fund player 1 with a Red crystal so the active-player guard (not mana shortage) rejects them.
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[1].crystals.red = 1;
    assert!(!enumerate_legal_actions(&state, 1)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    let mut reject_undo = UndoStack::new();
    let seal_action = LegalAction::RemoveMagicalSeal {
        row: 2,
        mana_color: ManaColor::Red,
    };
    assert!(apply_action(&mut state, &mut reject_undo, 1, &seal_action).is_err());
    assert_eq!(lowest_blocking_seal(&state).map(|s| s.row), Some(2));
    assert_eq!(state.players[1].crystals.red, 1);
    assert!(!reject_undo.can_undo());
    state.players[1].crystals.red = 0;

    // Ended game blocks direct execution.
    state.game_ended = true;
    assert!(apply_action(&mut state, &mut reject_undo, 0, &seal_action).is_err());
    state.game_ended = false;

    // Maze entry blocks enumeration and direct execution.
    state.players[0].maze_entry = Some(mk_types::state::MazeEntryState {
        hex_coord: HexCoord::new(0, 0),
        site_type: SiteType::Maze,
        chosen_unit_instance_id: None,
        baseline_move_points: 0,
    });
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    assert!(apply_action(&mut state, &mut reject_undo, 0, &seal_action).is_err());
    state.players[0].maze_entry = None;

    // Forced AnnounceEndOfRound/ForfeitTurn (empty hand & deck) blocks direct execution.
    let saved_hand = std::mem::take(&mut state.players[0].hand);
    let saved_deck = std::mem::take(&mut state.players[0].deck);
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    assert!(apply_action(&mut state, &mut reject_undo, 0, &seal_action).is_err());
    state.players[0].hand = saved_hand;
    state.players[0].deck = saved_deck;

    // All-wounds lock blocks enumeration and direct execution.
    let saved_hand = std::mem::replace(
        &mut state.players[0].hand,
        vec![mk_types::ids::CardId::from(mk_data::cards::CARD_WOUND)],
    );
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    assert!(apply_action(&mut state, &mut reject_undo, 0, &seal_action).is_err());
    state.players[0].hand = saved_hand;

    // Cooperative assault pre-move blocks enumeration and direct execution.
    state.cooperative_assault = Some(mk_types::state::CooperativeAssaultState {
        target: mk_types::state::CooperativeAssaultTarget::default(),
        proposer_idx: 0,
        city_coord: HexCoord::new(0, 0),
        city_color: None,
        secondary_city_color: None,
        participants: vec![mk_types::state::CooperativeAssaultParticipant {
            player_id: PlayerId::from("player_0"),
            player_idx: 0,
            assault_origin: HexCoord::new(0, 0),
            assigned_garrison_tokens: Vec::new(),
            challenged_rampaging_hexes: Vec::new(),
            defeated_garrison_tokens: Vec::new(),
            entered: false,
            completed: false,
        }],
        active_participant_idx: 0,
    });
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
    assert!(apply_action(&mut state, &mut reject_undo, 0, &seal_action).is_err());
    state.cooperative_assault = None;
}

#[test]
fn other_player_keep_half_fame_and_blitz_bonus_respect_seal_cap() {
    // 1. Keep assault: player starts so uncapped half-fame hits cap 7 exactly.
    // Award clamps to 7 (+half gained), so half-fame reduction must be 0 (no over-subtraction).
    let mut cfg = full_conquest_2p();
    cfg.variants = CompetitiveVariantsConfig {
        magical_seals: Some(MagicalSealsVariant::Mild),
        ..Default::default()
    };
    let mut state = create_multiplayer_game(
        33,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    enter_player_turns(&mut state);
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2], // 8 -> cap 7
        color: ManaColor::Green,
    }];
    let enemy_id = mk_data::enemies::ENEMY_FREEZERS;
    let enemy_fame = mk_data::enemies::get_enemy(enemy_id).unwrap().fame;
    let expected_half = enemy_fame.div_ceil(2);
    let keep_coord = HexCoord::new(0, 0);
    if let Some(hex) = state.map.hexes.get_mut(&keep_coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(PlayerId::from("player_1")),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.players[0].position = Some(keep_coord);
    state.players[0].fame = 7i32 - expected_half as i32;
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    state.combat = Some(make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("g0", enemy_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        Some(("g0", CombatType::Melee)),
    ));
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(
        state.players[0].fame, 7,
        "Keep half-fame reduction must not over-subtract from seal-clamped fame"
    );

    // 2. Keep assault from fame 2 with cap 7 and an even higher-fame garrison:
    // cumulative halved delta is high_half (3), so fame becomes 2 + 3 = 5 directly.
    let high_enemy_id = mk_data::enemies::ENEMY_ICE_GOLEMS;
    let high_enemy_fame = mk_data::enemies::get_enemy(high_enemy_id).unwrap().fame;
    let high_half = high_enemy_fame.div_ceil(2);
    state.players[0].fame = 2;
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    state.combat = Some(make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("g1", high_enemy_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        Some(("g1", CombatType::Melee)),
    ));
    apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    let expected_final = 2 + high_half;
    assert_eq!(state.players[0].fame, expected_final as i32);
    assert_eq!(state.combat_garrison_raw_fame, high_enemy_fame);
    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.players[0].fame, expected_final as i32);

    // 3. Provoked rampaging enemy + Keep garrison sequentially under seal cap:
    // Start at fame 1, cap 7. Kill rampaging enemy first (fills fame to 7, +6 non-garrison),
    // then kill required garrison enemy (+0 actual). Keep half-fame MUST NOT steal from
    // the rampaging enemy's Fame -> final fame must stay 7.
    let rampager_id = mk_data::enemies::ENEMY_PROWLERS;
    let rampager_fame = mk_data::enemies::get_enemy(rampager_id).unwrap().fame;
    let garrison_id = mk_data::enemies::ENEMY_IRONCLADS;
    let garrison_fame = mk_data::enemies::get_enemy(garrison_id).unwrap().fame;
    state.players[0].fame = 7i32 - rampager_fame as i32;
    state.combat_garrison_raw_fame = 0;
    state.combat = Some(make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("r0", rampager_id, false),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        Some(("r0", CombatType::Melee)),
    ));
    state
        .combat
        .as_mut()
        .unwrap()
        .enemies
        .push(make_basic_enemy("g_seq", garrison_id, true));
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat_garrison_raw_fame, 0);

    // Now kill the required garrison enemy at cap (0 actual Fame gained, raw tracked).
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from("g_seq")]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat_garrison_raw_fame, garrison_fame);
    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(
        state.players[0].fame, 7,
        "Keep half-fame reduction must not steal Fame earned from a provoked rampaging enemy"
    );

    // 4. Blitz cascading level-up bonus must stop at the sealed Row 3 cap (7).
    let mut blitz_cfg = blitz_conquest_2p();
    blitz_cfg.fame_per_level_crossed = 4;
    blitz_cfg.variants = CompetitiveVariantsConfig {
        magical_seals: Some(MagicalSealsVariant::Mild),
        ..Default::default()
    };
    let mut blitz = create_multiplayer_game(
        55,
        &[Hero::Arythea, Hero::Tovak],
        blitz_cfg,
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    place_initial_tiles(&mut blitz);
    enter_player_turns(&mut blitz);
    blitz.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2], // 8 -> cap 7
        color: ManaColor::White,
    }];
    blitz.players[0].fame = 2;
    blitz.players[0].level = 1;
    award_fame(&mut blitz, 0, 3); // 2 -> 5 (crosses Row 2 at 3)
    assert_eq!(blitz.players[0].fame, 5);
    mk_engine::end_turn::process_level_ups_pub(&mut blitz, 0);
    // +4 Blitz bonus (5 + 4 = 9) must clamp at 7 (never leak onto sealed Row 3).
    assert_eq!(blitz.players[0].fame, 7);
    assert_eq!(blitz.players[0].level, 2);
}

#[test]
fn enemy_defeated_events_allocate_non_garrison_first_under_seal_cap() {
    let mut state = setup_mp_with_seals(77, MagicalSealsVariant::Mild);
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2], // 8 -> cap 7
        color: ManaColor::Red,
    }];

    // Place required garrison enemy (Ironclads, fame 4) BEFORE provoked rampager (Prowlers, fame 2).
    // Starting at fame 5 with cap 7 -> total actual gain is 2.
    // Settlement allocates non-garrison first (Prowlers = 2, Ironclads = 0), so emitted events must agree.
    let keep_coord = HexCoord::new(1, 0);
    let garrison_id = mk_data::enemies::ENEMY_IRONCLADS;
    let rampager_id = mk_data::enemies::ENEMY_PROWLERS;
    assert_eq!(mk_data::enemies::get_enemy(garrison_id).unwrap().fame, 4);
    assert_eq!(mk_data::enemies::get_enemy(rampager_id).unwrap().fame, 2);

    state.players[0].fame = 5;
    state.combat_garrison_raw_fame = 0;
    let mut combat = make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("g_first", garrison_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        Some(("g_first", CombatType::Melee)),
    );
    combat
        .enemies
        .push(make_basic_enemy("r_second", rampager_id, false));
    combat.declared_attack_targets = Some(vec![
        CombatInstanceId::from("g_first"),
        CombatInstanceId::from("r_second"),
    ]);
    state.combat = Some(combat);
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.fire = 30;

    let mut undo = UndoStack::new();
    let result = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat_garrison_raw_fame, 4);
    assert!(result.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(0),
            ..
        } if enemy_id.as_str() == garrison_id
    )));
    assert!(result.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(2),
            ..
        } if enemy_id.as_str() == rampager_id
    )));
}

#[test]
fn other_player_keep_two_attacks_garrison_first_under_seal_preserves_fame() {
    let mut state = setup_mp_with_seals(88, MagicalSealsVariant::Mild);
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2], // 8 -> cap 7
        color: ManaColor::Red,
    }];
    let keep_coord = HexCoord::new(0, 0);
    if let Some(hex) = state.map.hexes.get_mut(&keep_coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(PlayerId::from("player_1")),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.players[0].position = Some(keep_coord);
    state.players[0].fame = 2;

    let garrison_id = mk_data::enemies::ENEMY_HEROES;
    let rampager_id = mk_data::enemies::ENEMY_DIGGERS;
    assert_eq!(mk_data::enemies::get_enemy(garrison_id).unwrap().fame, 5);
    assert_eq!(mk_data::enemies::get_enemy(rampager_id).unwrap().fame, 2);

    let mut combat = make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("g_heroes", garrison_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        Some(("g_heroes", CombatType::Melee)),
    );
    combat
        .enemies
        .push(make_basic_enemy("r_diggers", rampager_id, false));
    state.combat = Some(combat);

    let mut undo = UndoStack::new();
    // Attack 1: defeat garrison (raw 5 -> halved 3, 2 -> 5).
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    let r1 = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 5);
    assert_eq!(state.combat_garrison_raw_fame, 5);
    assert!(r1.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(3),
            ..
        } if enemy_id.as_str() == garrison_id
    )));

    // Attack 2: defeat provoked rampager (5 -> 7).
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from("r_diggers")]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    let r2 = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert!(r2.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(2),
            ..
        } if enemy_id.as_str() == rampager_id
    )));

    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(
        state.players[0].fame, 7,
        "defeating garrison then rampager under cap 7 must yield 2 + ceil(5/2) + 2 = 7"
    );

    // Control: single combined attack on the same enemies yields identical final Fame and events.
    state.players[0].fame = 2;
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    let mut combined = make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("g_heroes_c", garrison_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        Some(("g_heroes_c", CombatType::Melee)),
    );
    combined
        .enemies
        .push(make_basic_enemy("r_diggers_c", rampager_id, false));
    combined.declared_attack_targets = Some(vec![
        CombatInstanceId::from("g_heroes_c"),
        CombatInstanceId::from("r_diggers_c"),
    ]);
    state.combat = Some(combined);
    let rc = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert!(rc.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(3),
            ..
        } if enemy_id.as_str() == garrison_id
    )));
    assert!(rc.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(2),
            ..
        } if enemy_id.as_str() == rampager_id
    )));
    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.players[0].fame, 7);
}

#[test]
fn other_player_fortified_multi_token_garrison_uses_cumulative_halving_and_event_parity() {
    let mut state = setup_mp_with_seals(89, MagicalSealsVariant::Mild);
    state.magical_seals.clear();
    let tower_coord = HexCoord::new(0, 0);
    if let Some(hex) = state.map.hexes.get_mut(&tower_coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::MageTower,
            owner: Some(PlayerId::from("player_1")),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.players[0].position = Some(tower_coord);
    state.players[0].fame = 0;

    let first_id = mk_data::enemies::ENEMY_ICE_MAGES;
    let second_id = mk_data::enemies::ENEMY_FIRE_MAGES;
    assert_eq!(mk_data::enemies::get_enemy(first_id).unwrap().fame, 5);
    assert_eq!(mk_data::enemies::get_enemy(second_id).unwrap().fame, 5);

    let mut combat = make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("v0", first_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        tower_coord,
        Some(("v0", CombatType::Melee)),
    );
    combat
        .enemies
        .push(make_basic_enemy("v1", second_id, true));
    state.combat = Some(combat);

    let mut undo = UndoStack::new();
    // Attack 1: 0 -> 5 raw awards ceil(5/2) = 3.
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    let r1 = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat_garrison_raw_fame, 5);
    assert!(r1.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(3),
            ..
        } if enemy_id.as_str() == first_id
    )));

    // Attack 2: 5 -> 10 raw awards ceil(10/2) - ceil(5/2) = 2 (total 5, not 3 + 3 = 6).
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from("v1")]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    let r2 = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 5);
    assert_eq!(state.combat_garrison_raw_fame, 10);
    assert!(r2.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(2),
            ..
        } if enemy_id.as_str() == second_id
    )));

    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.players[0].fame, 5);
    assert_eq!(state.combat_garrison_raw_fame, 0);
}

#[test]
fn other_player_fortified_empty_pile_does_not_halve_non_garrison_fame() {
    let mut state = setup_mp_with_seals(90, MagicalSealsVariant::Mild);
    state.magical_seals.clear();
    let keep_coord = HexCoord::new(0, 0);
    if let Some(hex) = state.map.hexes.get_mut(&keep_coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(PlayerId::from("player_1")),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.players[0].position = Some(keep_coord);
    state.players[0].fame = 0;
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("bonus_fame_1"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_ARYTHEA_RITUAL_OF_PAIN),
            player_id: state.players[0].id.clone(),
        },
        scope: ModifierScope::SelfScope,
        duration: ModifierDuration::Combat,
        effect: ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy: 1,
            exclude_summoned: true,
        },
        created_at_round: state.round,
        created_by_player_id: state.players[0].id.clone(),
    });

    // Empty garrison pile: only a provoked rampager (required == false).
    let rampager_id = ENEMY_PROWLERS;
    assert_eq!(mk_data::enemies::get_enemy(rampager_id).unwrap().fame, 2);
    state.combat = Some(make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("r_only", rampager_id, false),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        Some(("r_only", CombatType::Melee)),
    ));
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;

    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat_garrison_raw_fame, 0);

    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(
        state.players[0].fame, 3,
        "empty-pile OtherPlayerFortifiedSite must never halve rampager or bonus Fame"
    );
}

#[test]
fn other_player_fortified_interactive_combat_bonus_uses_cumulative_delta() {
    let mut state = setup_mp_with_seals(91, MagicalSealsVariant::Mild);
    state.magical_seals.clear();
    let keep_coord = HexCoord::new(0, 0);
    if let Some(hex) = state.map.hexes.get_mut(&keep_coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(PlayerId::from("player_1")),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.players[0].position = Some(keep_coord);
    state.players[0].fame = 0;

    let first_id = mk_data::enemies::ENEMY_HEROES;
    let second_id = mk_data::enemies::ENEMY_FIRE_MAGES;
    assert_eq!(mk_data::enemies::get_enemy(first_id).unwrap().fame, 5);
    assert_eq!(mk_data::enemies::get_enemy(second_id).unwrap().fame, 5);

    let mut combat = make_combat_state(
        CombatPhase::AssignDamage,
        make_basic_enemy("g0", first_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        None,
    );
    let mut second = make_basic_enemy("g1", second_id, true);
    second.is_blocked = true;
    second.attacks_blocked = vec![true];
    combat.enemies.push(second);
    combat.enemies[0].is_defeated = true;
    combat.fame_gained = 3;
    combat.interactive_combat = Some(InteractiveCombatState {
        overseer_id: state.players[1].id.clone(),
        target_enemy_instance_id: CombatInstanceId::from("g0"),
        selected_color: Some(ManaColor::Blue),
        reveal_status: InteractiveCombatRevealStatus::RuledOutRed,
        bonus_fame_settled: false,
    });
    state.combat_garrison_raw_fame = 5;
    state.players[0].fame = 3;
    state.combat = Some(combat);

    let mut undo = UndoStack::new();
    // Transition AssignDamage -> Attack reveals Blue on defeated 5-Fame garrison:
    // 5 -> 6 raw adds ceil(6/2) - ceil(5/2) = 0, while recording raw = 6.
    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat_garrison_raw_fame, 6);
    assert!(
        state
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .bonus_fame_settled
    );

    // Defeating second 5-Fame garrison advances raw 6 -> 11: ceil(11/2) - ceil(6/2) = 6 - 3 = 3.
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from("g1")]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    let r2 = apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 6);
    assert_eq!(state.combat_garrison_raw_fame, 11);
    assert!(r2.events.iter().any(|ev| matches!(
        ev,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained: Some(3),
            ..
        } if enemy_id.as_str() == second_id
    )));

    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.players[0].fame, 6);

    // Under a seal cap, a +1 Interactive Combat bonus that brings raw 2 -> 3 clamps to 0 while
    // still advancing combat_garrison_raw_fame and marking bonus_fame_settled.
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2], // 8 -> cap 7
        color: ManaColor::Red,
    }];
    let mut cap_combat = make_combat_state(
        CombatPhase::AssignDamage,
        make_basic_enemy("g_cap", ENEMY_PROWLERS, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        keep_coord,
        None,
    );
    let mut cap_second = make_basic_enemy("g_cap_2", ENEMY_PROWLERS, true);
    cap_second.is_blocked = true;
    cap_second.attacks_blocked = vec![true];
    cap_combat.enemies.push(cap_second);
    cap_combat.enemies[0].is_defeated = true;
    cap_combat.fame_gained = 1;
    cap_combat.interactive_combat = Some(InteractiveCombatState {
        overseer_id: state.players[1].id.clone(),
        target_enemy_instance_id: CombatInstanceId::from("g_cap"),
        selected_color: Some(ManaColor::Blue),
        reveal_status: InteractiveCombatRevealStatus::RuledOutRed,
        bonus_fame_settled: false,
    });
    state.combat_garrison_raw_fame = 2;
    state.players[0].fame = 7;
    state.combat = Some(cap_combat);

    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat_garrison_raw_fame, 3);
    assert!(
        state
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .bonus_fame_settled
    );
}

#[test]
fn other_player_fortified_mid_combat_seal_removal_does_not_refund_clamped_garrison_fame() {
    let mut state = setup_mp_with_seals(92, MagicalSealsVariant::Mild);
    enter_player_turns(&mut state);
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2], // 8 -> cap 7
        color: ManaColor::Red,
    }];
    let tower_coord = HexCoord::new(0, 0);
    if let Some(hex) = state.map.hexes.get_mut(&tower_coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::MageTower,
            owner: Some(PlayerId::from("player_1")),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.players[0].position = Some(tower_coord);
    state.players[0].fame = 6;
    state.players[0].pure_mana.push(make_token(ManaColor::Red));

    let first_id = mk_data::enemies::ENEMY_ICE_MAGES;
    let second_id = mk_data::enemies::ENEMY_FIRE_MAGES;
    let mut combat = make_combat_state(
        CombatPhase::Attack,
        make_basic_enemy("v0", first_id, true),
        CombatContext::OtherPlayerFortifiedSite,
        false,
        tower_coord,
        Some(("v0", CombatType::Melee)),
    );
    combat
        .enemies
        .push(make_basic_enemy("v1", second_id, true));
    state.combat = Some(combat);

    let mut undo = UndoStack::new();
    // Attack 1: 0 -> 5 raw wants ceil(5/2) = 3, clamped to +1 (6 -> 7, 2 discarded).
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat_garrison_raw_fame, 5);

    // Remove the seal mid-combat; discarded excess must not be refunded.
    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: ManaColor::Red,
        },
    )
    .unwrap();
    assert!(state.magical_seals.is_empty());
    assert_eq!(state.players[0].fame, 7);

    // Attack 2: 5 -> 10 raw adds ceil(10/2) - ceil(5/2) = 2 (7 -> 9, not 11).
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from("v1")]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    apply_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack).unwrap();
    assert_eq!(state.players[0].fame, 9);
    assert_eq!(state.combat_garrison_raw_fame, 10);

    apply_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase).unwrap();
    assert_eq!(state.players[0].fame, 9);
}

