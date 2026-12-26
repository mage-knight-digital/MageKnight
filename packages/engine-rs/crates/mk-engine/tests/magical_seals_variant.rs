//! Integration tests for Lost Legion "Slowing Down the Leader: Magical Seals" (#503).

use mk_data::levels::LEVEL_THRESHOLDS;
use mk_data::scenarios::{
    blitz_conquest_2p, full_conquest_2p, SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_FULL_CONQUEST_2P,
};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::process_level_ups_pub;
use mk_engine::fame::{award_fame, fame_cap, init_magical_seals, lowest_blocking_seal};
use mk_engine::higher_level_draft::begin_higher_level_draft;
use mk_engine::legal_actions::{
    enumerate_legal_actions, enumerate_legal_actions_with_undo,
    immediate_blocking_pending_player_idx,
};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    CombatContext, CombatPhase, CombatType, Hero, MagicalSealsVariant, ManaColor, RoundPhase,
    TimeOfDay,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, PlayerId, SourceDieId, TacticId,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride};
use mk_types::pending::{ActivePending, PendingChoice, ChoiceResolution};
use mk_types::rng::RngState;
use mk_types::state::{
    CombatEnemy, CombatEnemyOrigin, CombatState, Crystals, GameState, MagicalSeal, ManaToken,
    ManaTokenSource, PlayerFlags, SourceDie, StoredManaDie,
};

fn setup_competitive_game(
    seed: u32,
    variant: Option<MagicalSealsVariant>,
) -> GameState {
    let mut cfg = full_conquest_2p();
    cfg.magical_seals = variant;
    let mut state = create_multiplayer_game(seed, &[Hero::Arythea, Hero::Tovak], cfg, SCENARIO_FULL_CONQUEST_2P);
    place_initial_tiles(&mut state);
    state
}

fn enter_player_turns(state: &mut GameState) {
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from(mk_data::tactics::TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(mk_data::tactics::TACTIC_GREAT_START));
    state.source.dice.clear();
}

fn count_color(seals: &[MagicalSeal], color: ManaColor) -> usize {
    seals.iter().filter(|s| s.color == color).count()
}

fn make_die(id: &str, color: ManaColor) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    }
}

#[test]
fn no_seals_consumes_zero_rng() {
    let mut rng_a = RngState::new(12345);
    let rng_b = RngState::new(12345);
    let seals = init_magical_seals(None, &mut rng_a);
    assert!(seals.is_empty());
    assert_eq!(rng_a.counter, 0);
    assert_eq!(rng_a.counter, rng_b.counter);
    assert_eq!(rng_a.seed, rng_b.seed);
}

#[test]
fn mild_seals_places_shuffled_basics_on_rows_3_5_7_9() {
    let state = setup_competitive_game(42, Some(MagicalSealsVariant::Mild));
    let seals = &state.magical_seals;
    assert_eq!(seals.len(), 4);
    assert_eq!(
        seals.iter().map(|s| s.row).collect::<Vec<_>>(),
        vec![3, 5, 7, 9]
    );
    assert_eq!(
        seals.iter().map(|s| s.threshold).collect::<Vec<_>>(),
        vec![
            LEVEL_THRESHOLDS[2],
            LEVEL_THRESHOLDS[4],
            LEVEL_THRESHOLDS[6],
            LEVEL_THRESHOLDS[8],
        ]
    );
    assert_eq!(count_color(seals, ManaColor::Red), 1);
    assert_eq!(count_color(seals, ManaColor::Blue), 1);
    assert_eq!(count_color(seals, ManaColor::Green), 1);
    assert_eq!(count_color(seals, ManaColor::White), 1);

    // Deterministic for the same seed.
    let state_repeat = setup_competitive_game(42, Some(MagicalSealsVariant::Mild));
    assert_eq!(state.magical_seals, state_repeat.magical_seals);
}

#[test]
fn heavy_seals_places_gold_on_row_2_and_paired_basics_on_rows_3_to_10() {
    let state = setup_competitive_game(99, Some(MagicalSealsVariant::Heavy));
    let seals = &state.magical_seals;
    assert_eq!(seals.len(), 9);
    assert_eq!(
        seals[0],
        MagicalSeal {
            row: 2,
            threshold: LEVEL_THRESHOLDS[1],
            color: ManaColor::Gold,
        }
    );
    assert_eq!(
        seals.iter().map(|s| s.row).collect::<Vec<_>>(),
        (2..=10).collect::<Vec<_>>()
    );
    for (seal, row) in seals.iter().zip(2u32..=10) {
        assert_eq!(seal.threshold, LEVEL_THRESHOLDS[(row - 1) as usize]);
    }
    assert_eq!(count_color(seals, ManaColor::Gold), 1);
    assert_eq!(count_color(seals, ManaColor::Red), 2);
    assert_eq!(count_color(seals, ManaColor::Blue), 2);
    assert_eq!(count_color(seals, ManaColor::Green), 2);
    assert_eq!(count_color(seals, ManaColor::White), 2);
}

#[test]
fn starting_fame_is_clamped_by_active_seals() {
    let mut mild_cfg = full_conquest_2p();
    mild_cfg.starting_level = 3;
    mild_cfg.higher_level_draft = true;
    mild_cfg.higher_level_influence_per_level = 6;
    mild_cfg.magical_seals = Some(MagicalSealsVariant::Mild);
    let mut mild_state =
        create_multiplayer_game(7, &[Hero::Arythea, Hero::Tovak], mild_cfg, SCENARIO_FULL_CONQUEST_2P);
    assert_eq!(mild_state.players[0].fame, LEVEL_THRESHOLDS[2] - 1);
    assert_eq!(mild_state.players[0].level, 2);
    // Clamped to level 2 -> draft uses effective level 2, NOT unclamped starting_level 3.
    begin_higher_level_draft(&mut mild_state, 0);
    match mild_state.players[0].pending.active.as_ref() {
        Some(ActivePending::HigherLevelDraft(draft)) => {
            assert_eq!(draft.starting_level, 2);
            assert_eq!(draft.influence_remaining, 12);
        }
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    }

    let mut heavy_cfg = full_conquest_2p();
    heavy_cfg.starting_level = 4;
    heavy_cfg.higher_level_draft = true;
    heavy_cfg.magical_seals = Some(MagicalSealsVariant::Heavy);
    let heavy_state = create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak],
        heavy_cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    assert_eq!(heavy_state.players[0].fame, LEVEL_THRESHOLDS[1] - 1);
    assert_eq!(heavy_state.players[0].level, 1);
    // Clamped to level 1 -> no free higher-level crystals and no queued level-up rewards.
    assert_eq!(heavy_state.players[0].crystals, Crystals::default());
    assert!(heavy_state.players[0].pending.active.is_none());
    assert!(heavy_state.players[0].pending.deferred.is_empty());
    assert_eq!(immediate_blocking_pending_player_idx(&heavy_state), None);
}

#[test]
fn award_fame_clamps_discards_excess_and_never_retroactively_refunds() {
    let mut state = setup_competitive_game(1, None);
    enter_player_turns(&mut state);
    state.magical_seals = vec![
        MagicalSeal {
            row: 3,
            threshold: LEVEL_THRESHOLDS[2],
            color: ManaColor::Red,
        },
        MagicalSeal {
            row: 5,
            threshold: LEVEL_THRESHOLDS[4],
            color: ManaColor::Blue,
        },
    ];
    state.players[0].fame = 6;
    assert_eq!(fame_cap(&state), Some(7));

    let gained = award_fame(&mut state, 0, 5);
    assert_eq!(gained, 1);
    assert_eq!(state.players[0].fame, 7);

    // Removing the Row-3 seal must NOT restore the lost 4 excess fame.
    state.players[0].pure_mana.push(ManaToken {
        source: ManaTokenSource::Effect,
        color: ManaColor::Red,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: ManaColor::Red,
        },
        epoch,
    )
    .expect("remove red seal");
    assert!(res.events.contains(&GameEvent::MagicalSealRemoved {
        player_id: PlayerId::from("player_0"),
        row: 3,
        mana_color: ManaColor::Red,
    }));
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(lowest_blocking_seal(&state).map(|s| s.row), Some(5));

    // Player already above cap is never reduced.
    state.players[0].fame = 25;
    assert_eq!(award_fame(&mut state, 0, 3), 0);
    assert_eq!(state.players[0].fame, 25);
}

#[test]
fn basic_seal_accepts_gold_wild_by_day_rejects_gold_at_night_and_discards_token() {
    let mut state = setup_competitive_game(11, None);
    enter_player_turns(&mut state);
    state.time_of_day = TimeOfDay::Day;
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2],
        color: ManaColor::Blue,
    }];
    state.players[0].pure_mana.push(ManaToken {
        source: ManaTokenSource::Effect,
        color: ManaColor::Gold,
        cannot_power_spells: false,
    });

    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(actions.contains(&LegalAction::RemoveMagicalSeal {
        row: 3,
        mana_color: ManaColor::Blue,
    }));

    // At Night without AllowGoldAtNight, Gold cannot pay for a Basic seal.
    state.time_of_day = TimeOfDay::Night;
    let night_actions = enumerate_legal_actions(&state, 0).actions;
    assert!(
        !night_actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );

    // Back to Day: execute with Gold wild; Source stays empty and token is consumed.
    state.time_of_day = TimeOfDay::Day;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: ManaColor::Blue,
        },
        epoch,
    )
    .expect("gold wild removes basic seal by day");
    assert!(state.magical_seals.is_empty());
    assert!(state.players[0].pure_mana.is_empty());
    assert!(state.source.dice.is_empty());
    assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(!state.players[0].flags.contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
}

#[test]
fn gold_seal_uses_direct_sources_without_gold_wild_redundancy_and_respects_day_night_dungeon() {
    let mut state = setup_competitive_game(12, None);
    enter_player_turns(&mut state);
    state.time_of_day = TimeOfDay::Day;
    state.magical_seals = vec![MagicalSeal {
        row: 2,
        threshold: LEVEL_THRESHOLDS[1],
        color: ManaColor::Gold,
    }];
    state.source.dice.push(make_die("d_gold", ManaColor::Gold));

    // Only Gold die in Source -> exactly 1 RemoveMagicalSeal action (Gold), NOT 5!
    let day_seal_actions: Vec<_> = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        day_seal_actions,
        vec![LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Gold,
        }]
    );

    // Add a Red crystal too -> choosing Red spends the Red crystal, leaving the Gold die intact.
    state.players[0].crystals.red = 1;
    let day_both: Vec<_> = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        day_both,
        vec![
            LegalAction::RemoveMagicalSeal {
                row: 2,
                mana_color: ManaColor::Red,
            },
            LegalAction::RemoveMagicalSeal {
                row: 2,
                mana_color: ManaColor::Gold,
            },
        ]
    );
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Red,
        },
        epoch,
    )
    .expect("red crystal removes gold seal");
    assert_eq!(state.players[0].crystals.red, 0);
    assert!(state.source.dice[0].taken_by_player_id.is_none());

    // Night outside Dungeon: Gold token disallowed, Black token allowed.
    state.magical_seals = vec![MagicalSeal {
        row: 2,
        threshold: LEVEL_THRESHOLDS[1],
        color: ManaColor::Gold,
    }];
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].pure_mana = vec![
        ManaToken {
            source: ManaTokenSource::Effect,
            color: ManaColor::Gold,
            cannot_power_spells: false,
        },
        ManaToken {
            source: ManaTokenSource::Effect,
            color: ManaColor::Black,
            cannot_power_spells: false,
        },
    ];
    let night_seal_actions: Vec<_> = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        night_seal_actions,
        vec![LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Black,
        }]
    );

    // Day inside Dungeon (night_mana_rules == true): Black allowed, Gold disallowed unless AllowGoldAtNight.
    state.time_of_day = TimeOfDay::Day;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        night_mana_rules: true,
        ..CombatState::default()
    }));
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

    // AllowGoldAtNight unlocks Gold even under Dungeon night rules.
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("allow_gold"),
        source: ModifierSource::Skill {
            skill_id: mk_types::ids::SkillId::from(mk_data::skills::SKILL_ARYTHEA_DARK_PATHS),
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
fn source_one_die_per_turn_and_undo_restoration() {
    let mut state = setup_competitive_game(15, None);
    enter_player_turns(&mut state);
    state.time_of_day = TimeOfDay::Day;
    state.magical_seals = vec![
        MagicalSeal {
            row: 3,
            threshold: LEVEL_THRESHOLDS[2],
            color: ManaColor::Red,
        },
        MagicalSeal {
            row: 5,
            threshold: LEVEL_THRESHOLDS[4],
            color: ManaColor::Blue,
        },
    ];
    state.source.dice = vec![
        make_die("d_red", ManaColor::Red),
        make_die("d_blue", ManaColor::Blue),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: ManaColor::Red,
        },
        epoch,
    )
    .expect("spend red source die on row 3 seal");
    assert_eq!(lowest_blocking_seal(&state).map(|s| s.row), Some(5));
    // Shared 1-die-per-turn budget is now exhausted so Blue Source die cannot break row 5 seal.
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );

    // Undo restores both the seal and the Source die budget.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch)
        .expect("undo seal removal");
    assert_eq!(state.magical_seals.len(), 2);
    assert_eq!(lowest_blocking_seal(&state).map(|s| s.row), Some(3));
    assert!(state.players[0].used_die_ids.is_empty());
    assert!(
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::RemoveMagicalSeal {
                row: 3,
                mana_color: ManaColor::Red,
            })
    );
}

#[test]
fn seal_removal_respects_lowest_only_and_ineligible_windows() {
    let mut state = setup_competitive_game(21, None);
    state.time_of_day = TimeOfDay::Day;
    state.magical_seals = vec![
        MagicalSeal {
            row: 3,
            threshold: LEVEL_THRESHOLDS[2],
            color: ManaColor::Red,
        },
        MagicalSeal {
            row: 5,
            threshold: LEVEL_THRESHOLDS[4],
            color: ManaColor::Blue,
        },
    ];
    state.players[0].pure_mana = vec![
        ManaToken {
            source: ManaTokenSource::Effect,
            color: ManaColor::Red,
            cannot_power_spells: false,
        },
        ManaToken {
            source: ManaTokenSource::Effect,
            color: ManaColor::Blue,
            cannot_power_spells: false,
        },
    ];

    // Disallowed during TacticsSelection.
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );

    enter_player_turns(&mut state);

    // Direct call for non-lowest row fails without mutating state.
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 5,
            mana_color: ManaColor::Blue,
        },
        epoch,
    );
    assert!(err.is_err());
    assert_eq!(state.magical_seals.len(), 2);

    // Out-of-turn player cannot remove seals.
    state.players[1].pure_mana.push(ManaToken {
        source: ManaTokenSource::Effect,
        color: ManaColor::Red,
        cannot_power_spells: false,
    });
    assert!(
        !enumerate_legal_actions(&state, 1)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );

    // Allowed during RangedSiege, Block, Attack; disallowed during AssignDamage.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block, CombatPhase::Attack] {
        state.combat = Some(Box::new(CombatState {
            phase,
            ..CombatState::default()
        }));
        assert!(
            enumerate_legal_actions(&state, 0)
                .actions
                .contains(&LegalAction::RemoveMagicalSeal {
                    row: 3,
                    mana_color: ManaColor::Red,
                }),
            "expected RemoveMagicalSeal in {phase:?}"
        );
    }
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::AssignDamage,
        ..CombatState::default()
    }));
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );
    state.combat = None;

    // Disallowed while resting.
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );
    state.players[0].flags.remove(PlayerFlags::IS_RESTING);

    // Disallowed while pending choice is active.
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(mk_data::cards::CARD_MARCH)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![],
        continuation: vec![],
        resolution: ChoiceResolution::Standard,
        movement_bonus_applied: false,
    }));
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );
    state.players[0].pending.active = None;

    // Disallowed when forced to announce/forfeit (empty hand and deck).
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );

    // Disallowed under all-wounds lock.
    state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)];
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
    );
}

#[test]
fn gold_seal_follows_canonical_payment_priority() {
    // 1. Restricted token (cannot_power_spells: true) preferred over unrestricted token.
    let mut state = setup_competitive_game(21, None);
    enter_player_turns(&mut state);
    state.time_of_day = TimeOfDay::Day;
    state.magical_seals = vec![MagicalSeal {
        row: 2,
        threshold: LEVEL_THRESHOLDS[1],
        color: ManaColor::Gold,
    }];
    state.players[0].pure_mana = vec![
        ManaToken {
            source: ManaTokenSource::Effect,
            color: ManaColor::Red,
            cannot_power_spells: false,
        },
        ManaToken {
            source: ManaTokenSource::Effect,
            color: ManaColor::Red,
            cannot_power_spells: true,
        },
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Red,
        },
        epoch,
    )
    .expect("restricted red token removes gold seal");
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert!(!state.players[0].pure_mana[0].cannot_power_spells);

    // 2. Shared Source die preferred over reserved Mana Steal die of the same color.
    state.magical_seals = vec![MagicalSeal {
        row: 2,
        threshold: LEVEL_THRESHOLDS[1],
        color: ManaColor::Gold,
    }];
    state.players[0].pure_mana.clear();
    let stolen_id = SourceDieId::from("d_stolen");
    let shared_id = SourceDieId::from("d_shared");
    state.source.dice = vec![
        SourceDie {
            id: stolen_id.clone(),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: Some(PlayerId::from("player_0")),
        },
        SourceDie {
            id: shared_id.clone(),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: stolen_id.clone(),
        color: ManaColor::Red,
    });
    state.players[0].tactic_state.mana_steal_used_this_turn = false;
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 2,
            mana_color: ManaColor::Red,
        },
        epoch,
    )
    .expect("shared red die removes gold seal before reserved Mana Steal die");
    assert!(
        state.players[0].used_die_ids.contains(&shared_id),
        "expected shared Source die to be spent first"
    );
    assert!(!state.players[0].tactic_state.mana_steal_used_this_turn);
}

#[test]
fn other_player_keep_half_fame_does_not_over_subtract_when_clamped() {
    let mut state = setup_competitive_game(33, None);
    enter_player_turns(&mut state);
    state.magical_seals = vec![MagicalSeal {
        row: 3,
        threshold: LEVEL_THRESHOLDS[2],
        color: ManaColor::Red,
    }];

    // Start at fame 5 with cap 7; defeat a 5-fame garrison enemy (gained 2, clamped from 5).
    // Half of 5 rounded up is 3, so reduction must be 0 (player stays at 7, NOT 6).
    let enemy_id = mk_data::enemies::ENEMY_MEDUSA;
    let enemy_def = mk_data::enemies::get_enemy(enemy_id).unwrap();
    let enemy_fame = enemy_def.fame;
    assert_eq!(enemy_fame, 5);
    let make_keep_enemy = |id: &str, eid: &str, defeated: bool, required: bool| CombatEnemy {
        instance_id: CombatInstanceId::from(id),
        enemy_id: EnemyId::from(eid),
        is_blocked: false,
        is_defeated: defeated,
        damage_assigned: false,
        attacks_blocked: vec![false],
        attacks_damage_assigned: vec![false],
        attacks_cancelled: vec![false],
        origin: CombatEnemyOrigin::MapToken {
            token_id: EnemyTokenId::from("tok_0"),
            hex_coord: HexCoord::new(0, 0),
        },
        is_required_for_conquest: required,
        summoned_by_instance_id: None,
        is_summoner_hidden: false,
    };
    let make_keep_combat = || CombatState {
        phase: CombatPhase::Attack,
        combat_context: CombatContext::OtherPlayerFortifiedSite,
        combat_hex_coord: Some(HexCoord::new(0, 0)),
        enemies: vec![make_keep_enemy("garrison_0", enemy_id, true, true)],
        ..CombatState::default()
    };

    state.players[0].fame = 5;
    state.combat = Some(Box::new(make_keep_combat()));
    let actual = award_fame(&mut state, 0, enemy_fame);
    assert_eq!(actual, 2);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.fame_gained = actual;
        combat.garrison_fame_gained = actual;
    }
    assert_eq!(state.players[0].fame, 7);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .expect("end combat phase");
    assert_eq!(state.players[0].fame, 7);

    // Partial clamp: start at fame 3 with cap 7; gain 4 (clamped from 5).
    // Half of 5 rounded up is 3, so reduction is 4 - 3 = 1 -> ends at 6.
    state.players[0].fame = 3;
    state.combat = Some(Box::new(make_keep_combat()));
    let actual_partial = award_fame(&mut state, 0, enemy_fame);
    assert_eq!(actual_partial, 4);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.fame_gained = actual_partial;
        combat.garrison_fame_gained = actual_partial;
    }
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .expect("end combat phase");
    assert_eq!(state.players[0].fame, 6);

    // Mixed garrison (Medusa, 5 Fame) + provoked rampaging enemy (Prowlers, 2 Fame)
    // settled in the SAME attack under Row-3 cap 7 starting from Fame 3:
    // non-garrison gets 2, garrison gets remaining 2 (clamped from 5), ceil(5/2) = 3,
    // so reduction is 2.saturating_sub(3) = 0 -> stays at 7 (never drops to 6).
    let rampaging_id = mk_data::enemies::ENEMY_PROWLERS;
    assert_eq!(mk_data::enemies::get_enemy(rampaging_id).unwrap().fame, 2);
    state.players[0].fame = 3;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        combat_context: CombatContext::OtherPlayerFortifiedSite,
        combat_hex_coord: Some(HexCoord::new(0, 0)),
        enemies: vec![
            make_keep_enemy("rampaging_0", rampaging_id, false, false),
            make_keep_enemy("garrison_0", enemy_id, false, true),
        ],
        declared_attack_targets: Some(vec![
            CombatInstanceId::from("rampaging_0"),
            CombatInstanceId::from("garrison_0"),
        ]),
        declared_attack_type: Some(CombatType::Melee),
        ..CombatState::default()
    }));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .expect("resolve mixed attack");
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 4);
    assert_eq!(state.combat.as_ref().unwrap().garrison_fame_gained, 2);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .expect("end mixed combat");
    assert_eq!(state.players[0].fame, 7);

    // Mixed sequential: defeat rampaging (2 Fame: 3 -> 5) first, then garrison (5 Fame: 5 -> 7).
    state.players[0].fame = 3;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        combat_context: CombatContext::OtherPlayerFortifiedSite,
        combat_hex_coord: Some(HexCoord::new(0, 0)),
        enemies: vec![
            make_keep_enemy("rampaging_0", rampaging_id, false, false),
            make_keep_enemy("garrison_0", enemy_id, false, true),
        ],
        declared_attack_targets: Some(vec![CombatInstanceId::from("rampaging_0")]),
        declared_attack_type: Some(CombatType::Melee),
        ..CombatState::default()
    }));
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .expect("defeat rampaging first");
    assert_eq!(state.players[0].fame, 5);
    assert_eq!(state.combat.as_ref().unwrap().garrison_fame_gained, 0);

    {
        let combat = state.combat.as_mut().unwrap();
        combat.declared_attack_targets = Some(vec![CombatInstanceId::from("garrison_0")]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .expect("defeat garrison second");
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.combat.as_ref().unwrap().garrison_fame_gained, 2);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .expect("end sequential mixed combat");
    assert_eq!(state.players[0].fame, 7);
}

#[test]
fn blitz_cascading_bonus_respects_sealed_row_cap() {
    let mut cfg = blitz_conquest_2p();
    cfg.magical_seals = Some(MagicalSealsVariant::Mild);
    let mut state = create_multiplayer_game(55, &[Hero::Arythea, Hero::Tovak], cfg, SCENARIO_BLITZ_CONQUEST_2P);
    place_initial_tiles(&mut state);
    enter_player_turns(&mut state);

    // Blitz gives +1 Fame per level crossed when crossing Row 2 (threshold 3).
    // Row 3 is sealed (threshold 8, cap 7).
    assert_eq!(state.scenario_config.fame_per_level_crossed, 1);

    // Case 1: fame = 6, level = 1 -> +1 bonus lands exactly on cap 7.
    state.players[0].fame = 6;
    state.players[0].level = 1;
    process_level_ups_pub(&mut state, 0);
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.players[0].level, 2);

    // Case 2: fame = 7, level = 1 -> bonus is clamped to 0 and stops cleanly at 7.
    state.players[0].fame = 7;
    state.players[0].level = 1;
    process_level_ups_pub(&mut state, 0);
    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.players[0].level, 2);
}

#[test]
fn client_state_projects_magical_seals() {
    let state = setup_competitive_game(77, Some(MagicalSealsVariant::Mild));
    let client = to_client_state(&state, &PlayerId::from("player_0"));
    assert_eq!(client.magical_seals, state.magical_seals);
}
