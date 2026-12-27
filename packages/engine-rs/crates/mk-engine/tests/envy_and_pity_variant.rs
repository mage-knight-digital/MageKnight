use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_WOUND};
use mk_data::scenarios::{
    first_reconnaissance_2p, full_conquest_3p, full_cooperation_2p,
    SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_CONQUEST_3P, SCENARIO_FULL_COOPERATION_2P,
};
use mk_data::units::UNIT_MAGIC_FAMILIARS;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::legal_actions::{
    enumerate_legal_actions, enumerate_legal_actions_with_undo, interactive_player_id,
};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, EnvyAndPityVariant, Hero, RoundPhase, SiteType, TimeOfDay, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::ActivePending;
use mk_types::state::{
    CompetitiveVariantsConfig, GameState, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit,
    Site,
};

fn setup_mp_envy_pity(seed: u32, variant: EnvyAndPityVariant, player_count: usize) -> GameState {
    let mut cfg = match player_count {
        2 => first_reconnaissance_2p(),
        3 => full_conquest_3p(),
        _ => panic!("unsupported test player count"),
    };
    cfg.variants = CompetitiveVariantsConfig {
        envy_and_pity: Some(variant),
        ..Default::default()
    };
    let heroes: &[Hero] = match player_count {
        2 => &[Hero::Arythea, Hero::Tovak],
        3 => &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        _ => unreachable!(),
    };
    let scenario_id = match player_count {
        2 => SCENARIO_FIRST_RECONNAISSANCE_2P,
        3 => SCENARIO_FULL_CONQUEST_3P,
        _ => unreachable!(),
    };
    let mut state = create_multiplayer_game(seed, heroes, cfg, scenario_id);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.round = 1;
    state.time_of_day = TimeOfDay::Day;
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    state.players_with_final_turn.clear();
    for p in &mut state.players {
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
    }
    state
}

fn count_all_wounds(state: &GameState, player_idx: usize) -> usize {
    let p = &state.players[player_idx];
    p.hand
        .iter()
        .chain(p.discard.iter())
        .chain(p.play_area.iter())
        .chain(p.deck.iter())
        .chain(p.time_bending_set_aside_cards.iter())
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn forfeit_to_end_round(
    state: &mut GameState,
    undo: &mut UndoStack,
    ending_player_idx: usize,
) -> Vec<GameEvent> {
    state.current_player_index = ending_player_idx as u32;
    state.players_with_final_turn = vec![state.players[ending_player_idx].id.clone()];
    let res = apply_legal_action(
        state,
        undo,
        ending_player_idx,
        &LegalAction::ForfeitTurn,
        state.action_epoch,
    )
    .expect("ForfeitTurn should end round");
    res.events
}

#[test]
fn normal_day_envy_adds_wound_to_sole_leader_and_emits_event_for_non_ending_leader() {
    let mut state = setup_mp_envy_pity(11, EnvyAndPityVariant::Normal, 2);
    state.wound_pile_count = Some(10);
    state.players[0].fame = 12;
    state.players[1].fame = 4;
    // Give both players regular cards so deck shuffle includes the new Envy wound.
    state.players[0].discard = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[1].discard = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];

    let mut undo = UndoStack::new();
    // player_1 ends the round while player_0 is the sole Fame leader.
    let events = forfeit_to_end_round(&mut state, &mut undo, 1);

    assert_eq!(state.round, 2);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(count_all_wounds(&state, 0), 1, "sole leader must receive 1 Envy wound");
    assert_eq!(count_all_wounds(&state, 1), 1, "last place must NOT get Pity on Normal Day");
    assert_eq!(state.wound_pile_count, Some(9));
    assert!(
        state.players[1].pending.active.is_none(),
        "Normal Day must not prompt Pity"
    );
    let wound_events: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { .. }))
        .collect();
    assert_eq!(wound_events.len(), 1, "expected exactly 1 WoundTaken event");
    assert!(matches!(
        wound_events[0],
        GameEvent::WoundTaken { player_id } if *player_id == state.players[0].id
    ));
}

#[test]
fn normal_day_envy_does_not_double_emit_when_ending_player_is_leader() {
    let mut state = setup_mp_envy_pity(13, EnvyAndPityVariant::Normal, 2);
    state.players[0].fame = 9;
    state.players[1].fame = 2;
    state.players[0].discard = vec![CardId::from(CARD_MARCH)];
    state.players[1].discard = vec![CardId::from(CARD_MARCH)];

    let mut undo = UndoStack::new();
    let events = forfeit_to_end_round(&mut state, &mut undo, 0);

    assert_eq!(count_all_wounds(&state, 0), 1);
    let leader_wound_events = events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { player_id } if *player_id == state.players[0].id))
        .count();
    assert_eq!(leader_wound_events, 1, "must emit WoundTaken exactly once");
}

#[test]
fn envy_adds_zero_wounds_on_fame_tie() {
    let mut state = setup_mp_envy_pity(17, EnvyAndPityVariant::Normal, 2);
    state.wound_pile_count = Some(10);
    state.players[0].fame = 8;
    state.players[1].fame = 8;
    state.players[0].discard = vec![CardId::from(CARD_MARCH)];
    state.players[1].discard = vec![CardId::from(CARD_MARCH)];

    let mut undo = UndoStack::new();
    let events = forfeit_to_end_round(&mut state, &mut undo, 0);

    assert_eq!(count_all_wounds(&state, 0), 0);
    assert_eq!(count_all_wounds(&state, 1), 0);
    assert_eq!(state.wound_pile_count, Some(10));
    assert!(!events.iter().any(|e| matches!(e, GameEvent::WoundTaken { .. })));
}

#[test]
fn normal_night_pity_prompts_tied_last_with_wounds_skips_zero_wound_and_preserves_meditation_bonus() {
    let mut state = setup_mp_envy_pity(19, EnvyAndPityVariant::Normal, 3);
    state.time_of_day = TimeOfDay::Night;
    state.wound_pile_count = Some(5);
    state.players[0].fame = 10; // leader — no Envy on Normal Night
    state.players[1].fame = 3; // tied last, HAS 1 wound + meditation bonus
    state.players[2].fame = 3; // tied last, 0 wounds -> auto-draw

    state.players[0].discard = vec![CardId::from(CARD_MARCH)];
    state.players[1].hand_limit = 2;
    state.players[1].meditation_hand_limit_bonus = 1;
    state.players[1].discard = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
    ];
    state.players[2].discard = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    forfeit_to_end_round(&mut state, &mut undo, 0);

    // No Envy on Normal Night.
    assert_eq!(count_all_wounds(&state, 0), 0);
    // P2 had 0 wounds -> NOT prompted, auto-drew.
    assert!(state.players[2].pending.active.is_none());
    assert!(!state.players[2].hand.is_empty());
    // P1 paused pre-draw with PityWoundChoice and all cards in deck.
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert!(state.players[1].hand.is_empty());
    assert_eq!(state.players[1].deck.len(), 4);
    assert_eq!(state.players[1].meditation_hand_limit_bonus, 1);
    assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));
    assert!(enumerate_legal_actions(&state, 0).actions.is_empty());
    assert!(enumerate_legal_actions(&state, 2).actions.is_empty());

    // Client snapshot exposes envyAndPity and pity_wound_choice pending kind.
    let client = to_client_state(&state, &state.players[1].id);
    assert_eq!(client.envy_and_pity, Some(EnvyAndPityVariant::Normal));
    assert_eq!(
        client.players[1].pending.as_ref().map(|p| p.kind.as_str()),
        Some("pity_wound_choice")
    );

    let p1_actions = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
    assert_eq!(
        p1_actions,
        vec![
            LegalAction::ResolvePityWound { remove_wound: true },
            LegalAction::ResolvePityWound { remove_wound: false },
        ]
    );

    // Removing 1 wound decrements total wounds, increments wound_pile_count,
    // consumes meditation_hand_limit_bonus (hand_limit 2 + 1 = 3 cards drawn),
    // and checkpoints undo so the player cannot peek and undo.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    )
    .expect("ResolvePityWound(true) should succeed");

    assert!(state.players[1].pending.active.is_none());
    assert_eq!(count_all_wounds(&state, 1), 0);
    assert_eq!(state.wound_pile_count, Some(6));
    assert_eq!(state.players[1].hand.len(), 3, "2 base + 1 meditation bonus");
    assert_eq!(state.players[1].deck.len(), 0);
    assert_eq!(state.players[1].meditation_hand_limit_bonus, 0);
    assert!(!undo.can_undo(), "ResolvePityWound must set an undo checkpoint");

    // Tactics selection resumes normally once Pity resolves (lowest Fame, tied last -> later Round Order P2 picks first).
    assert_eq!(state.current_tactic_selector, Some(state.players[2].id.clone()));
    assert!(enumerate_legal_actions(&state, 2)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::SelectTactic { .. })));
}

#[test]
fn intense_mode_applies_both_envy_and_pity_on_day_and_night_and_sequential_tied_pity() {
    let mut state = setup_mp_envy_pity(23, EnvyAndPityVariant::Intense, 3);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].fame = 15; // sole leader -> gets Envy wound
    state.players[1].fame = 2; // tied last, has wound -> Pity prompt #1
    state.players[2].fame = 2; // tied last, has wound -> Pity prompt #2
    state.players[0].discard = vec![CardId::from(CARD_MARCH)];
    state.players[1].discard = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[2].discard = vec![CardId::from(CARD_WOUND), CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    forfeit_to_end_round(&mut state, &mut undo, 0);

    // Envy applied on Night under Intense mode.
    assert_eq!(count_all_wounds(&state, 0), 1);
    // Both tied last-place players queued sequentially.
    assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));
    assert!(enumerate_legal_actions(&state, 2).actions.is_empty());

    // P1 keeps wounds.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: false },
        epoch,
    )
    .expect("P1 decline pity should succeed");
    assert_eq!(count_all_wounds(&state, 1), 1);
    assert!(!state.players[1].hand.is_empty());

    // P2 is now routed next before TacticsSelection resumes.
    assert_eq!(interactive_player_id(&state), Some(&state.players[2].id));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        2,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    )
    .expect("P2 remove pity should succeed");
    assert_eq!(count_all_wounds(&state, 2), 0);
    assert!(!state.players[2].hand.is_empty());
    // Lowest Fame tied between P1 and P2 -> P2 (later in Round Order) picks tactics first.
    assert_eq!(state.current_tactic_selector, Some(state.players[2].id.clone()));
    assert!(enumerate_legal_actions(&state, 2)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::SelectTactic { .. })));
}

#[test]
fn pity_defers_magic_familiars_unit_maintenance_without_overwriting() {
    let mut state = setup_mp_envy_pity(29, EnvyAndPityVariant::Normal, 2);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].fame = 10;
    state.players[1].fame = 1;
    state.players[0].discard = vec![CardId::from(CARD_MARCH)];
    state.players[1].discard = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("unit_mf_1"),
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: Some(ManaToken {
            color: BasicManaColor::Blue.into(),
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }),
    });

    let mut undo = UndoStack::new();
    forfeit_to_end_round(&mut state, &mut undo, 0);

    // PityWoundChoice must NOT be overwritten by UnitMaintenance.
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    )
    .expect("ResolvePityWound should succeed");

    // UnitMaintenance is now queued on P1 after draw, without blocking TacticsSelection.
    // P1 has lowest Fame (1 < 10), so P1 is current_tactic_selector and can SelectTactic.
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::UnitMaintenance(_))
    ));
    assert_eq!(state.current_tactic_selector, Some(state.players[1].id.clone()));
    assert!(enumerate_legal_actions(&state, 1)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::SelectTactic { .. })));
}

#[test]
fn game_ending_round_and_solo_and_coop_skip_envy_and_pity() {
    // 1. Final round limit skips Envy & Pity.
    let mut final_round = setup_mp_envy_pity(31, EnvyAndPityVariant::Intense, 2);
    final_round.round = final_round.scenario_config.total_rounds;
    final_round.players[0].fame = 10;
    final_round.players[1].fame = 1;
    final_round.players[1].discard = vec![CardId::from(CARD_WOUND)];
    let mut undo = UndoStack::new();
    forfeit_to_end_round(&mut final_round, &mut undo, 0);
    assert!(final_round.game_ended);
    assert_eq!(count_all_wounds(&final_round, 0), 0);
    assert_eq!(count_all_wounds(&final_round, 1), 1);
    assert!(final_round.players[1].pending.active.is_none());

    // 2. Solo defensively ignores envy_and_pity.
    let mut solo = create_solo_game(37, Hero::Arythea);
    solo.scenario_config.variants.envy_and_pity = Some(EnvyAndPityVariant::Intense);
    solo.round_phase = RoundPhase::PlayerTurns;
    solo.round = 1;
    solo.players[0].hand.clear();
    solo.players[0].deck.clear();
    solo.players[0].discard = vec![CardId::from(CARD_WOUND)];
    let mut solo_undo = UndoStack::new();
    forfeit_to_end_round(&mut solo, &mut solo_undo, 0);
    assert_eq!(solo.round, 2, "solo round must actually advance");
    assert!(solo.players[0].pending.active.is_none());
    assert_eq!(count_all_wounds(&solo, 0), 1);

    // 3. Cooperative scenario defensively ignores envy_and_pity.
    let mut coop_cfg = full_cooperation_2p();
    coop_cfg.variants.envy_and_pity = Some(EnvyAndPityVariant::Intense);
    let mut coop = create_multiplayer_game(
        41,
        &[Hero::Arythea, Hero::Tovak],
        coop_cfg,
        SCENARIO_FULL_COOPERATION_2P,
    );
    coop.round_phase = RoundPhase::PlayerTurns;
    coop.round = 1;
    coop.players[0].fame = 10;
    coop.players[1].fame = 1;
    coop.players[1].discard = vec![CardId::from(CARD_WOUND)];
    coop.end_of_round_announced_by = Some(coop.players[0].id.clone());
    let mut coop_undo = UndoStack::new();
    forfeit_to_end_round(&mut coop, &mut coop_undo, 0);
    assert_eq!(coop.round, 2, "coop round must actually advance");
    assert_eq!(count_all_wounds(&coop, 0), 0);
    assert!(coop.players[1].pending.active.is_none());
}

#[test]
fn eliminated_players_are_excluded_from_envy_and_pity() {
    let mut state = setup_mp_envy_pity(43, EnvyAndPityVariant::Intense, 3);
    state.players[0].fame = 20;
    state.players[0].flags.insert(PlayerFlags::ELIMINATED);
    state.players[1].fame = 10; // highest among active players
    state.players[2].fame = 2; // lowest among active players
    state.players[1].discard = vec![CardId::from(CARD_MARCH)];
    state.players[2].discard = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];

    let mut undo = UndoStack::new();
    forfeit_to_end_round(&mut state, &mut undo, 1);

    assert_eq!(count_all_wounds(&state, 0), 0, "eliminated player gets no Envy");
    assert_eq!(count_all_wounds(&state, 1), 1, "active leader gets Envy");
    assert!(matches!(
        state.players[2].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
}

#[test]
fn normal_day_envy_emits_wound_taken_when_magical_glade_heals_same_turn() {
    let mut state = setup_mp_envy_pity(47, EnvyAndPityVariant::Normal, 2);
    state.players[0].fame = 2; // sole leader (below level-up threshold)
    state.players[1].fame = 0;
    // Place leader on an unburned Magical Glade with 1 Wound in hand and a played card.
    let glade_coord = HexCoord::new(0, 0);
    state.players[0].position = Some(glade_coord);
    state
        .map
        .hexes
        .get_mut(&glade_coord.key())
        .expect("origin hex exists")
        .site = Some(Site {
        site_type: SiteType::MagicalGlade,
        owner: None,
        is_conquered: false,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[1].discard = vec![CardId::from(CARD_MARCH)];
    state.current_player_index = 0;
    state.players_with_final_turn = vec![state.players[0].id.clone()];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndTurn,
        epoch,
    )
    .expect("EndTurn on Magical Glade should end round");

    assert_eq!(state.round, 2);
    // Net wound count is unchanged (1 healed by Glade, 1 added by Envy).
    assert_eq!(count_all_wounds(&state, 0), 1);
    let leader_wound_events = res
        .events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { player_id } if *player_id == state.players[0].id))
        .count();
    assert_eq!(
        leader_wound_events, 1,
        "Envy WoundTaken must emit exactly once even when Glade auto-heals 1 wound on the same EndTurn"
    );
}

#[test]
fn pity_without_wound_in_deck_only_enumerates_keep_and_rejects_remove() {
    let mut state = setup_mp_envy_pity(53, EnvyAndPityVariant::Normal, 2);
    state.round_phase = RoundPhase::TacticsSelection;
    state.players[1].deck = vec![CardId::from(CARD_MARCH)];
    state.players[1].pending.active = Some(ActivePending::PityWoundChoice);

    let actions = enumerate_legal_actions(&state, 1).actions;
    assert_eq!(
        actions,
        vec![LegalAction::ResolvePityWound { remove_wound: false }]
    );

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolvePityWound { remove_wound: true },
            epoch,
        )
        .is_err(),
        "remove_wound: true must fail when deck has no Wound"
    );
}

#[test]
fn picking_turn_start_tactic_stashes_pending_until_unit_maintenance_finishes() {
    use mk_data::tactics::TACTIC_MANA_STEAL;
    use mk_data::units::UNIT_MAGIC_FAMILIARS;
    use mk_types::enums::ManaColor;
    use mk_types::ids::{TacticId, UnitInstanceId};
    use mk_types::pending::{UnitMaintenanceEntry, MAX_UNIT_MAINTENANCE};

    let mut state = setup_mp_envy_pity(59, EnvyAndPityVariant::Normal, 2);
    state.round_phase = RoundPhase::TacticsSelection;
    state.current_tactic_selector = Some(state.players[0].id.clone());
    state.available_tactics = vec![TacticId::from(TACTIC_MANA_STEAL)];
    state.source.dice = vec![mk_types::state::SourceDie {
        id: mk_types::ids::SourceDieId::from("die_0"),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    state.players[0].crystals.blue = 1;
    let unit_inst = UnitInstanceId::from("unit_fam_0");
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
        instance_id: unit_inst.clone(),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let mut entries = arrayvec::ArrayVec::<UnitMaintenanceEntry, MAX_UNIT_MAINTENANCE>::new();
    entries.push(UnitMaintenanceEntry {
        unit_instance_id: unit_inst.clone(),
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
    });
    state.players[0].pending.active = Some(ActivePending::UnitMaintenance(entries));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_MANA_STEAL),
        },
        epoch,
    )
    .expect("SelectTactic ManaSteal should succeed");

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::UnitMaintenance(_))
        ),
        "UnitMaintenance must remain active after picking ManaSteal"
    );
    assert!(
        matches!(
            state.players[0].pending.stashed_turn_start_pending.as_deref(),
            Some(ActivePending::TacticDecision(
                mk_types::pending::PendingTacticDecision::ManaSteal
            ))
        ),
        "ManaSteal pending should be stashed while UnitMaintenance is active"
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveUnitMaintenance {
            unit_instance_id: unit_inst,
            keep_unit: true,
            crystal_color: Some(BasicManaColor::Blue),
            new_mana_token_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .expect("ResolveUnitMaintenance should succeed");

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::TacticDecision(
                mk_types::pending::PendingTacticDecision::ManaSteal
            ))
        ),
        "stashed ManaSteal pending must restore once UnitMaintenance completes"
    );
    assert!(state.players[0].pending.stashed_turn_start_pending.is_none());
}
