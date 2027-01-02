use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FEAR, CARD_BANNER_OF_FORTITUDE,
    CARD_BANNER_OF_GLORY, CARD_BANNER_OF_PROTECTION, CARD_MARCH, CARD_MYSTERIOUS_BOX,
};
use mk_data::enemies::{ENEMY_FIRE_CATAPULT, ENEMY_ICE_GOLEMS, ENEMY_PROWLERS};
use mk_data::scenarios::{apply_higher_level_variant, solo_conquest, SCENARIO_SOLO_CONQUEST};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::{get_unit, UNIT_FORESTERS, UNIT_PEASANTS};
use mk_engine::action_pipeline::{apply_checked_action, CheckedApplyError};
use mk_engine::choice_description::describe_choice_option;
use mk_engine::combat::execute_enter_combat;
use mk_engine::effect_queue::{resolve_pending_choice, ResolveChoiceError};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_solo_game, create_solo_game_with_scenario, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{CombatContext, CombatPhase, GamePhase, Hero, RoundPhase, UnitState};
use mk_types::ids::{CardId, CombatInstanceId, EnemyTokenId, UnitId, UnitInstanceId};
use mk_types::legal_action::{HigherLevelDraftAction, LegalAction as A};
use mk_types::pending::{ActivePending, ChoiceResolution, LevelUpRewardPhase};
use mk_types::state::{
    BannerAttachment, GameState, MysteriousBoxUsage, PlayerFlags, PlayerUnit,
};

const UNIT_INST_0: &str = "unit_0";
const UNIT_INST_1: &str = "unit_1";
const UNIT_ASSIGNED_BANNERS: [&str; 5] = [
    CARD_BANNER_OF_COURAGE,
    CARD_BANNER_OF_FORTITUDE,
    CARD_BANNER_OF_PROTECTION,
    CARD_BANNER_OF_FEAR,
    CARD_BANNER_OF_GLORY,
];

fn apply_checked(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|e| panic!("checked action {action:?} failed: {e:?}"));
}

fn apply_first(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    pred: impl Fn(&A) -> bool,
) -> A {
    let menu = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let action = menu
        .actions
        .into_iter()
        .find(&pred)
        .unwrap_or_else(|| {
            let all = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
            panic!("matching action not found; legal={all:?}")
        });
    apply_checked_action(state, undo, player_idx, &action, menu.epoch)
        .unwrap_or_else(|e| panic!("apply_first failed on {action:?}: {e:?}"));
    action
}

fn make_unit(instance_id: &str, unit_id: &str, state: UnitState, wounded: bool) -> PlayerUnit {
    let def = get_unit(unit_id).expect("known unit_id");
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level: def.level,
        state,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn setup_mysterious_box_game(top_artifact: &str, units: Vec<PlayerUnit>) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Tovak);
    place_initial_tiles(&mut state);
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];
    state.players[0].units = units.into_iter().collect();
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(top_artifact)];
    state.decks.artifact_deck_initialized = true;
    (state, UndoStack::new())
}

fn setup_mysterious_box_combat(
    top_artifact: &str,
    enemy_ids: &[&str],
    phase: CombatPhase,
    units: Vec<PlayerUnit>,
) -> (GameState, UndoStack) {
    let (mut state, undo) = setup_mysterious_box_game(top_artifact, units);
    let tokens: Vec<EnemyTokenId> = enemy_ids
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format!("{id}_{i}")))
        .collect();
    execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .expect("enter combat");
    state.combat.as_mut().unwrap().phase = phase;
    (state, undo)
}

fn finish_pregame_higher_level(
    state: &mut GameState,
    undo: &mut UndoStack,
    wanted_artifact: &str,
    buy_units: usize,
) -> bool {
    let mut bought_artifact = false;
    let mut units_bought = 0usize;

    for _ in 0..40 {
        match state.players[0].pending.active.clone() {
            Some(ActivePending::LevelUpReward(reward)) => match reward.phase {
                LevelUpRewardPhase::SelectSkill => {
                    apply_first(state, undo, 0, |a| {
                        matches!(a, A::ChooseLevelUpSkill { .. })
                    });
                }
                LevelUpRewardPhase::SelectAdvancedAction => {
                    apply_first(state, undo, 0, |a| {
                        matches!(a, A::ChooseLevelUpAdvancedAction { .. })
                    });
                }
            },
            Some(ActivePending::HigherLevelDraft(draft)) => {
                if draft.free_aas_remaining > 0 && !draft.drawn_aas.is_empty() {
                    apply_checked(
                        state,
                        undo,
                        0,
                        &A::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
                        },
                    );
                    continue;
                }
                if !bought_artifact {
                    let Some(idx) = draft
                        .drawn_artifacts
                        .iter()
                        .position(|c| c.as_str() == wanted_artifact)
                    else {
                        return false;
                    };
                    let action = A::ResolveHigherLevelDraft {
                        action: HigherLevelDraftAction::BuyArtifact { index: idx },
                    };
                    if !enumerate_legal_actions_with_undo(state, 0, undo)
                        .actions
                        .contains(&action)
                    {
                        return false;
                    }
                    apply_checked(state, undo, 0, &action);
                    bought_artifact = true;
                    continue;
                }
                if units_bought < buy_units {
                    let cheapest = draft
                        .drawn_units
                        .iter()
                        .enumerate()
                        .filter_map(|(i, uid)| {
                            get_unit(uid.as_str()).map(|def| (i, def.influence_cost))
                        })
                        .min_by_key(|&(_, cost)| cost);
                    if let Some((idx, _)) = cheapest {
                        let action = A::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::BuyUnit { index: idx, mana_color: None },
                        };
                        if enumerate_legal_actions_with_undo(state, 0, undo)
                            .actions
                            .contains(&action)
                        {
                            apply_checked(state, undo, 0, &action);
                            units_bought += 1;
                            continue;
                        }
                    }
                    return false;
                }
                apply_checked(
                    state,
                    undo,
                    0,
                    &A::ResolveHigherLevelDraft {
                        action: HigherLevelDraftAction::Finish,
                    },
                );
                return bought_artifact && units_bought == buy_units;
            }
            _ => break,
        }
    }
    bought_artifact && units_bought == buy_units
}

fn find_solo_conquest_higher_level_seed(
    seed_range: std::ops::Range<u32>,
    wanted_artifact: &str,
    buy_units: usize,
    required_top_artifact: Option<&str>,
) -> (u32, GameState, UndoStack) {
    for seed in seed_range {
        let mut cfg = solo_conquest();
        apply_higher_level_variant(&mut cfg, 6, None).unwrap();
        let mut state =
            create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST);
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        if !finish_pregame_higher_level(&mut state, &mut undo, wanted_artifact, buy_units) {
            continue;
        }
        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == wanted_artifact)
        {
            continue;
        }
        if let Some(top) = required_top_artifact {
            if state.decks.artifact_deck.first().map(|c| c.as_str()) != Some(top) {
                continue;
            }
        }
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        return (seed, state, undo);
    }
    panic!(
        "no Solo Conquest L6 seed matched artifact={wanted_artifact} units={buy_units} top={required_top_artifact:?}"
    );
}

fn count_card_in_slice(cards: &[CardId], target: &str) -> usize {
    cards.iter().filter(|c| c.as_str() == target).count()
}

// =============================================================================
// 1. Audit reproduction tests (pure from_setup) & matched direct-Banner controls
// =============================================================================

#[test]
fn mysterious_box_banner_basic_zero_units_disallows_option_0_while_keeping_powered_and_unused() {
    let (seed, mut state, mut undo) = find_solo_conquest_higher_level_seed(
        1..5000,
        CARD_MYSTERIOUS_BOX,
        0,
        Some(CARD_BANNER_OF_GLORY),
    );
    assert!(state.players[0].units.is_empty());
    let fame_before = state.players[0].fame;

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    assert_eq!(
        state.players[0]
            .mysterious_box_state
            .as_ref()
            .map(|b| b.revealed_artifact_id.as_str()),
        Some(CARD_BANNER_OF_GLORY)
    );

    let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !menu.actions.contains(&A::ResolveChoice { choice_index: 0 }),
        "seed {seed}: Mysterious Box revealing Banner of Glory with 0 units must NOT offer Option 0; legal={:?}",
        menu.actions
    );
    assert!(
        menu.actions.contains(&A::ResolveChoice { choice_index: 1 }),
        "seed {seed}: Powered Banner of Glory (Option 1) must still be offered with 0 units"
    );
    assert!(
        menu.actions.contains(&A::ResolveChoice { choice_index: 2 }),
        "seed {seed}: Unused (Option 2) must still be offered with 0 units"
    );

    // Checked execution rejects Option 0 without mutating state.
    let err = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
        menu.epoch,
    );
    assert!(matches!(err, Err(CheckedApplyError::ActionNotLegal)));

    // Direct EffectQueue choice resolution also enforces parity without mutating state.
    let mut direct_probe = state.clone();
    let direct_err = resolve_pending_choice(&mut direct_probe, 0, 0);
    assert_eq!(direct_err, Err(ResolveChoiceError::InvalidChoiceIndex));
    assert_eq!(direct_probe.players[0].fame, fame_before);
    assert_eq!(
        direct_probe.players[0]
            .mysterious_box_state
            .as_ref()
            .map(|b| b.used_as),
        Some(MysteriousBoxUsage::Unused)
    );
    assert!(!direct_probe.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert!(matches!(
        direct_probe.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(c.resolution, ChoiceResolution::MysteriousBoxUse { .. })
    ));

    // Branch A: Powered (Option 1) still works with 0 units, grants +1 Fame, destroys Box at end of turn.
    {
        let mut pow_state = state.clone();
        let mut pow_undo = undo.clone();
        apply_checked(
            &mut pow_state,
            &mut pow_undo,
            0,
            &A::ResolveChoice { choice_index: 1 },
        );
        assert_eq!(pow_state.players[0].fame, fame_before + 1);
        assert_eq!(
            pow_state.players[0]
                .mysterious_box_state
                .as_ref()
                .map(|b| b.used_as),
            Some(MysteriousBoxUsage::Powered)
        );
        apply_checked(&mut pow_state, &mut pow_undo, 0, &A::EndTurn);
        assert_eq!(
            count_card_in_slice(&pow_state.players[0].removed_cards, CARD_MYSTERIOUS_BOX),
            1
        );
        assert_eq!(
            count_card_in_slice(&pow_state.players[0].discard, CARD_MYSTERIOUS_BOX),
            0
        );
        assert_eq!(
            pow_state.decks.artifact_deck.last().map(|c| c.as_str()),
            Some(CARD_BANNER_OF_GLORY)
        );
    }

    // Branch B: Unused (Option 2) still works with 0 units, grants 0 Fame, leaves PLAYED_CARD unset.
    {
        let mut skip_state = state.clone();
        let mut skip_undo = undo.clone();
        apply_checked(
            &mut skip_state,
            &mut skip_undo,
            0,
            &A::ResolveChoice { choice_index: 2 },
        );
        assert_eq!(skip_state.players[0].fame, fame_before);
        assert_eq!(
            skip_state.players[0]
                .mysterious_box_state
                .as_ref()
                .map(|b| b.used_as),
            Some(MysteriousBoxUsage::Unused)
        );
        assert!(!skip_state.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    }
}

#[test]
fn all_five_unit_assigned_banners_disallow_option_0_with_zero_units() {
    for banner_id in UNIT_ASSIGNED_BANNERS {
        let (mut state, mut undo) = setup_mysterious_box_game(banner_id, Vec::new());
        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !menu.actions.contains(&A::ResolveChoice { choice_index: 0 }),
            "Mysterious Box revealing {banner_id} with 0 units must NOT offer Option 0; legal={:?}",
            menu.actions
        );
        assert!(
            menu.actions.contains(&A::ResolveChoice { choice_index: 2 }),
            "Mysterious Box revealing {banner_id} must still offer Option 2 (Unused)"
        );
        let err = apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &A::ResolveChoice { choice_index: 0 },
            menu.epoch,
        );
        assert!(
            matches!(err, Err(CheckedApplyError::ActionNotLegal)),
            "Option 0 for {banner_id} with 0 units must be rejected"
        );
    }
}

#[test]
fn mysterious_box_banner_basic_with_one_unit_attaches_grants_fame_and_cleans_up_at_end_turn() {
    let (seed, mut state, mut undo) = find_solo_conquest_higher_level_seed(
        1..5000,
        CARD_MYSTERIOUS_BOX,
        1,
        Some(CARD_BANNER_OF_GLORY),
    );
    assert_eq!(state.players[0].units.len(), 1);
    let unit_iid = state.players[0].units[0].instance_id.clone();
    let fame_before = state.players[0].fame;
    let artifact_deck_len_before = state.decks.artifact_deck.len();

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    assert_eq!(state.decks.artifact_deck.len(), artifact_deck_len_before - 1);

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );

    assert!(
        state.players[0].pending.active.is_none(),
        "seed {seed}: single eligible unit should auto-attach without extra pending prompt"
    );
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_MYSTERIOUS_BOX
    );
    assert_eq!(state.players[0].attached_banners[0].unit_instance_id, unit_iid);
    assert_eq!(
        state.players[0]
            .mysterious_box_state
            .as_ref()
            .map(|b| b.used_as),
        Some(MysteriousBoxUsage::Banner)
    );
    assert_eq!(state.players[0].fame, fame_before + 1);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 1);

    // Using Mysterious Box as a Banner satisfies the 1-card turn requirement, so EndTurn is legal.
    let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(menu.actions.contains(&A::EndTurn));
    apply_checked(&mut state, &mut undo, 0, &A::EndTurn);

    // End-of-turn cleanup: Box discarded (NOT removed, NOT stuck on unit), revealed Banner on deck bottom.
    assert!(state.players[0].mysterious_box_state.is_none());
    assert!(
        state.players[0].attached_banners.is_empty(),
        "temporary Mysterious Box banner attachment must be removed at end of turn"
    );
    assert_eq!(
        count_card_in_slice(&state.players[0].discard, CARD_MYSTERIOUS_BOX),
        1,
        "Mysterious Box must move to discard exactly once"
    );
    assert_eq!(
        count_card_in_slice(&state.players[0].removed_cards, CARD_MYSTERIOUS_BOX),
        0
    );
    assert_eq!(
        count_card_in_slice(&state.players[0].hand, CARD_MYSTERIOUS_BOX),
        0
    );
    assert_eq!(
        count_card_in_slice(&state.players[0].play_area, CARD_MYSTERIOUS_BOX),
        0
    );
    assert_eq!(state.decks.artifact_deck.len(), artifact_deck_len_before);
    assert_eq!(
        state.decks.artifact_deck.last().map(|c| c.as_str()),
        Some(CARD_BANNER_OF_GLORY)
    );
    assert_eq!(
        count_card_in_slice(&state.decks.artifact_deck, CARD_BANNER_OF_GLORY),
        1
    );
}

#[test]
fn direct_banner_of_glory_controls_match_zero_and_one_unit_rules() {
    // Control 1: direct Banner of Glory with 0 units has neither PlayCardBasic nor AssignBanner.
    {
        let (seed, mut state, mut undo) =
            find_solo_conquest_higher_level_seed(1..500, CARD_BANNER_OF_GLORY, 0, None);
        assert!(state.players[0].units.is_empty());
        let hand_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_BANNER_OF_GLORY)
            .unwrap();
        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !menu.actions.iter().any(|a| matches!(
                a,
                A::PlayCardBasic { card_id, .. } | A::AssignBanner { card_id, .. }
                    if card_id.as_str() == CARD_BANNER_OF_GLORY
            )),
            "seed {seed}: direct Banner of Glory with 0 units must not offer Basic or AssignBanner"
        );
        let err = apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &A::PlayCardBasic {
                hand_index: hand_idx,
                card_id: CARD_BANNER_OF_GLORY.into(),
            },
            menu.epoch,
        );
        assert!(matches!(err, Err(CheckedApplyError::ActionNotLegal)));
    }

    // Control 2: direct Banner of Glory with 1 unit attaches via AssignBanner.
    {
        let (seed, mut state, mut undo) =
            find_solo_conquest_higher_level_seed(1..500, CARD_BANNER_OF_GLORY, 1, None);
        assert_eq!(state.players[0].units.len(), 1);
        let unit_iid = state.players[0].units[0].instance_id.clone();
        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(
                a,
                A::AssignBanner { card_id, unit_instance_id, .. }
                    if card_id.as_str() == CARD_BANNER_OF_GLORY && *unit_instance_id == unit_iid
            )
        });
        assert!(
            state.players[0].attached_banners.iter().any(|b| {
                b.banner_id.as_str() == CARD_BANNER_OF_GLORY && b.unit_instance_id == unit_iid
            }),
            "seed {seed}: direct AssignBanner must attach Banner of Glory to the unit"
        );
    }
}

// =============================================================================
// 2. Multi-unit selection & Undo
// =============================================================================

#[test]
fn mysterious_box_banner_two_units_prompts_unit_selection_defers_fame_and_supports_undo() {
    let (mut state, mut undo) = setup_mysterious_box_game(
        CARD_BANNER_OF_GLORY,
        vec![
            make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false),
            make_unit(UNIT_INST_1, UNIT_FORESTERS, UnitState::Ready, false),
        ],
    );
    let fame_before = state.players[0].fame;

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });

    // Check ChoiceDescription for Option 0 on a unit-assigned banner.
    let active = state.players[0]
        .pending
        .active
        .as_ref()
        .expect("expected MysteriousBoxUse choice");
    let label = describe_choice_option(active, &state.players[0], &state, 0);
    assert_eq!(label.as_deref(), Some("Attach banner_of_glory as banner"));

    // Choose Option 0 -> must open MysteriousBoxBannerTarget choice with 2 eligible units.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(
        state.players[0].fame, fame_before,
        "+1 Fame must wait until the target unit is chosen"
    );
    assert!(state.players[0].attached_banners.is_empty());
    assert_eq!(
        state.players[0]
            .mysterious_box_state
            .as_ref()
            .map(|b| b.used_as),
        Some(MysteriousBoxUsage::Banner)
    );
    match &state.players[0].pending.active {
        Some(active @ ActivePending::Choice(choice)) => {
            assert!(matches!(
                choice.resolution,
                ChoiceResolution::MysteriousBoxBannerTarget { ref eligible_unit_instance_ids }
                    if eligible_unit_instance_ids
                        == &[UnitInstanceId::from(UNIT_INST_0), UnitInstanceId::from(UNIT_INST_1)]
            ));
            assert_eq!(
                describe_choice_option(active, &state.players[0], &state, 0).as_deref(),
                Some("Attach banner to peasants")
            );
            assert_eq!(
                describe_choice_option(active, &state.players[0], &state, 1).as_deref(),
                Some("Attach banner to foresters")
            );
        }
        other => panic!("expected MysteriousBoxBannerTarget choice, got {other:?}"),
    }

    let target_menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        target_menu.actions,
        vec![
            A::ResolveChoice { choice_index: 0 },
            A::ResolveChoice { choice_index: 1 },
            A::Undo,
        ]
    );

    // Undo from MysteriousBoxBannerTarget restores MysteriousBoxUse with Unused state & flags.
    {
        let mut undo_probe = state.clone();
        let mut undo_stack = undo.clone();
        apply_checked(&mut undo_probe, &mut undo_stack, 0, &A::Undo);
        assert_eq!(
            undo_probe.players[0]
                .mysterious_box_state
                .as_ref()
                .map(|b| b.used_as),
            Some(MysteriousBoxUsage::Unused)
        );
        assert!(!undo_probe.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
        assert!(matches!(
            undo_probe.players[0].pending.active,
            Some(ActivePending::Choice(ref c))
                if matches!(c.resolution, ChoiceResolution::MysteriousBoxUse { .. })
        ));
    }

    // Select second unit (Foresters).
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 1 },
    );
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].fame, fame_before + 1);
    assert_eq!(state.players[0].attached_banners.len(), 1);
    assert_eq!(
        state.players[0].attached_banners[0].banner_id.as_str(),
        CARD_MYSTERIOUS_BOX
    );
    assert_eq!(
        state.players[0].attached_banners[0].unit_instance_id.as_str(),
        UNIT_INST_1
    );

    // Undo reverses unit selection cleanly and allows selecting Peasants instead.
    apply_checked(&mut state, &mut undo, 0, &A::Undo);
    assert!(state.players[0].attached_banners.is_empty());
    assert_eq!(state.players[0].fame, fame_before);
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(state.players[0].fame, fame_before + 1);
    assert_eq!(
        state.players[0].attached_banners[0].unit_instance_id.as_str(),
        UNIT_INST_0
    );
}

#[test]
fn mysterious_box_banner_two_units_in_combat_enumerates_both_targets_without_domination() {
    let (mut state, mut undo) = setup_mysterious_box_combat(
        CARD_BANNER_OF_GLORY,
        &[ENEMY_PROWLERS],
        CombatPhase::Block,
        vec![
            make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false),
            make_unit(UNIT_INST_1, UNIT_FORESTERS, UnitState::Ready, false),
        ],
    );
    let fame_before = state.players[0].fame;

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );

    let combat_target_menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        combat_target_menu.actions,
        vec![
            A::ResolveChoice { choice_index: 0 },
            A::ResolveChoice { choice_index: 1 },
            A::Undo,
        ],
        "both unit targets must be enumerated in combat without Noop domination"
    );

    // Attach to Foresters (index 1) and verify Banner of Glory +1 Block & +1 Fame apply.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 1 },
    );
    assert_eq!(state.players[0].fame, fame_before + 1);
    assert_eq!(
        state.players[0].attached_banners[0].unit_instance_id.as_str(),
        UNIT_INST_1
    );

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INST_1),
            ability_index: 0,
        },
    );
    assert_eq!(
        state.players[0].combat_accumulator.block, 4,
        "Foresters base Block 3 + Banner of Glory (+1) must be 4"
    );
    assert_eq!(state.players[0].fame, fame_before + 2);
}

// =============================================================================
// 3. All 5 unit-assigned Banner active/passive effects via Mysterious Box
// =============================================================================

#[test]
fn mysterious_box_banner_of_glory_grants_armor_attack_block_and_fame_in_combat() {
    // Block phase: attach Banner of Glory via Mysterious Box -> +1 Block & +1 Fame on unit block.
    {
        let (mut state, mut undo) = setup_mysterious_box_combat(
            CARD_BANNER_OF_GLORY,
            &[ENEMY_PROWLERS],
            CombatPhase::Block,
            vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
        );
        let fame_before = state.players[0].fame;

        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ResolveChoice { choice_index: 0 },
        );
        assert_eq!(state.players[0].fame, fame_before + 1);
        assert_eq!(
            mk_engine::combat_resolution::pvp_effective_unit_armor(&state, 0, 0),
            Some(4),
            "Peasants base armor 3 + Banner of Glory (+1) must be 4"
        );

        // Activate Peasants Block (ability 1: base Block 2 -> 3 with Glory, plus +1 Glory Fame).
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ActivateUnit {
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
                ability_index: 1,
            },
        );
        assert_eq!(state.players[0].combat_accumulator.block, 3);
        assert_eq!(
            state.players[0].fame,
            fame_before + 2,
            "+1 from Mysterious Box +1 from Banner of Glory unit block"
        );
    }

    // Attack phase: attach Banner of Glory via Mysterious Box -> +1 Attack & +1 Fame on unit attack.
    {
        let (mut state, mut undo) = setup_mysterious_box_combat(
            CARD_BANNER_OF_GLORY,
            &[ENEMY_PROWLERS],
            CombatPhase::Attack,
            vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
        );
        let fame_before = state.players[0].fame;

        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ResolveChoice { choice_index: 0 },
        );
        // Activate Peasants Attack (ability 0: base Attack 2 -> 3 with Glory, plus +1 Glory Fame).
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ActivateUnit {
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
                ability_index: 0,
            },
        );
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
        assert_eq!(
            state.players[0].fame,
            fame_before + 2,
            "+1 from Mysterious Box +1 from Banner of Glory unit attack"
        );
    }
}

#[test]
fn mysterious_box_banner_of_protection_grants_armor_and_fire_ice_resistance() {
    // 1. Fire Catapult (8 Fire) against Peasants (base armor 3 -> 4 + Fire resistance):
    //    Resistant unit absorbs up to 2 * effective_armor = 8 damage, so 0 damage leaks to hero.
    //    (Without +1 armor: 8 - 6 = 2 leaked -> 1 hero wound; without Fire resist: 8 - 4 = 4 -> 2 hero wounds.)
    {
        let (mut state, mut undo) = setup_mysterious_box_combat(
            CARD_BANNER_OF_PROTECTION,
            &[ENEMY_FIRE_CATAPULT],
            CombatPhase::Block,
            vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
        );

        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ResolveChoice { choice_index: 0 },
        );
        assert_eq!(
            mk_engine::combat_resolution::pvp_effective_unit_armor(&state, 0, 0),
            Some(4),
            "Peasants base armor 3 + Banner of Protection (+1) must be 4"
        );

        apply_checked(&mut state, &mut undo, 0, &A::EndCombatPhase);
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);

        let hand_wounds_before = count_card_in_slice(&state.players[0].hand, mk_data::cards::CARD_WOUND);
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            },
        );
        assert!(state.players[0].units[0].used_resistance_this_combat);
        assert_eq!(
            count_card_in_slice(&state.players[0].hand, mk_data::cards::CARD_WOUND),
            hand_wounds_before,
            "Banner of Protection (+1 armor + Fire resist) must absorb all 8 Fire damage with 0 hero wounds"
        );
    }

    // 2. Ice Golems (2 Ice + Paralyze) against Peasants (effective armor 4 + Ice resistance):
    //    2 <= 4 so Ice resistance absorbs the attack completely without wounding or destroying Peasants.
    {
        let (mut state, mut undo) = setup_mysterious_box_combat(
            CARD_BANNER_OF_PROTECTION,
            &[ENEMY_ICE_GOLEMS],
            CombatPhase::Block,
            vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
        );

        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ResolveChoice { choice_index: 0 },
        );
        apply_checked(&mut state, &mut undo, 0, &A::EndCombatPhase);
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            },
        );
        assert_eq!(
            state.players[0].units.len(),
            1,
            "Banner of Protection Ice resistance must prevent Paralyze destruction on 2 Ice"
        );
        assert!(
            !state.players[0].units[0].wounded,
            "Banner of Protection Ice resistance must prevent Peasants from taking a wound on 2 Ice"
        );
        assert!(state.players[0].units[0].used_resistance_this_combat);
    }
}

#[test]
fn mysterious_box_banner_of_fortitude_negates_wound_once_per_round() {
    let (mut state, mut undo) = setup_mysterious_box_combat(
        CARD_BANNER_OF_FORTITUDE,
        &[ENEMY_PROWLERS],
        CombatPhase::Block,
        vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
    );

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    // Option 1 (HealAllUnits) is combat-forbidden, Option 0 (attach banner) and Option 2 (skip) are legal.
    let box_menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(box_menu.actions.contains(&A::ResolveChoice { choice_index: 0 }));
    assert!(!box_menu.actions.contains(&A::ResolveChoice { choice_index: 1 }));
    assert!(box_menu.actions.contains(&A::ResolveChoice { choice_index: 2 }));

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );

    // Move to AssignDamage and assign Prowlers' 4 Physical attack to Peasants (armor 3):
    // Banner of Fortitude must negate the wound and flip is_used_this_round = true.
    apply_checked(&mut state, &mut undo, 0, &A::EndCombatPhase);
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
        },
    );
    assert!(
        !state.players[0].units[0].wounded,
        "Banner of Fortitude attached via Mysterious Box must negate the unit wound"
    );
    assert!(state.players[0].units[0].used_resistance_this_combat);
    assert!(state.players[0].attached_banners[0].is_used_this_round);

    // Once flipped, a second negation attempt on the same unit must fail.
    assert!(!mk_engine::action_pipeline::try_negate_wound_with_fortitude(
        &mut state,
        0,
        &UnitInstanceId::from(UNIT_INST_0),
    ));
}

#[test]
fn mysterious_box_banner_of_fear_cancels_enemy_attack_and_grants_fame_in_block_phase() {
    let (mut state, mut undo) = setup_mysterious_box_combat(
        CARD_BANNER_OF_FEAR,
        &[ENEMY_PROWLERS],
        CombatPhase::Block,
        vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
    );
    let fame_before = state.players[0].fame;
    let enemy_iid: CombatInstanceId = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );

    let combat_menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let use_fear = A::UseBannerFear {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
        enemy_instance_id: enemy_iid,
        attack_index: 0,
    };
    assert!(
        combat_menu.actions.contains(&use_fear),
        "UseBannerFear must be offered after attaching Banner of Fear via Mysterious Box; legal={:?}",
        combat_menu.actions
    );
    apply_checked(&mut state, &mut undo, 0, &use_fear);

    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_cancelled[0]);
    assert_eq!(
        state.players[0].fame,
        fame_before + 2,
        "+1 from Mysterious Box +1 from Banner of Fear cancel"
    );
}

#[test]
fn mysterious_box_banner_of_courage_readies_spent_unit_and_cleans_up_at_end_turn() {
    let (mut state, mut undo) = setup_mysterious_box_game(
        CARD_BANNER_OF_COURAGE,
        vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Spent, false)],
    );
    let fame_before = state.players[0].fame;

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(state.players[0].fame, fame_before + 1);

    let use_courage = A::UseBannerCourage {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
    };
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&use_courage));
    apply_checked(&mut state, &mut undo, 0, &use_courage);
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert!(state.players[0].attached_banners[0].is_used_this_round);

    // Spend unit again in same turn: once-per-round flip prevents a second UseBannerCourage.
    state.players[0].units[0].state = UnitState::Spent;
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&use_courage));

    // End turn: Box discarded, attachment stripped, Banner of Courage returned to artifact deck bottom.
    apply_checked(&mut state, &mut undo, 0, &A::EndTurn);
    assert!(state.players[0].attached_banners.is_empty());
    assert_eq!(
        count_card_in_slice(&state.players[0].discard, CARD_MYSTERIOUS_BOX),
        1
    );
    assert_eq!(
        state.decks.artifact_deck.last().map(|c| c.as_str()),
        Some(CARD_BANNER_OF_COURAGE)
    );
}

// =============================================================================
// 4. Eligibility edge cases & Banner of Command positive control
// =============================================================================

#[test]
fn mysterious_box_banner_replaces_existing_banner_and_respects_command_limit_and_maze_restrictions() {
    // 4a. Replacing an existing normal Banner discards the replaced Banner (Rulebook 8a).
    {
        let (mut state, mut undo) = setup_mysterious_box_game(
            CARD_BANNER_OF_GLORY,
            vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
        );
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            is_used_this_round: false,
        });

        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ResolveChoice { choice_index: 0 },
        );

        assert_eq!(state.players[0].attached_banners.len(), 1);
        assert_eq!(
            state.players[0].attached_banners[0].banner_id.as_str(),
            CARD_MYSTERIOUS_BOX
        );
        assert_eq!(
            count_card_in_slice(&state.players[0].discard, CARD_BANNER_OF_COURAGE),
            1,
            "replaced Banner of Courage must go to discard"
        );

        apply_checked(&mut state, &mut undo, 0, &A::EndTurn);
        assert!(state.players[0].attached_banners.is_empty());
        assert_eq!(
            count_card_in_slice(&state.players[0].discard, CARD_BANNER_OF_COURAGE),
            1
        );
        assert_eq!(
            count_card_in_slice(&state.players[0].discard, CARD_MYSTERIOUS_BOX),
            1
        );
        assert_eq!(
            state.decks.artifact_deck.last().map(|c| c.as_str()),
            Some(CARD_BANNER_OF_GLORY)
        );
    }

    // 4b. Unit holding Banner of Command at Command limit is excluded; other unit auto-attaches.
    {
        let (mut state, mut undo) = setup_mysterious_box_game(
            CARD_BANNER_OF_GLORY,
            vec![
                make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false),
                make_unit(UNIT_INST_1, UNIT_FORESTERS, UnitState::Ready, false),
            ],
        );
        // Level 1 -> 1 base command slot + 1 Banner of Command slot = 2 slots for 2 units (at limit).
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COMMAND),
            unit_instance_id: UnitInstanceId::from(UNIT_INST_1),
            is_used_this_round: false,
        });

        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ResolveChoice { choice_index: 0 },
        );

        // unit_1 cannot lose Banner of Command at Command limit, so unit_0 is the sole eligible unit.
        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].attached_banners.iter().any(|b| {
            b.banner_id.as_str() == CARD_BANNER_OF_COMMAND && b.unit_instance_id.as_str() == UNIT_INST_1
        }));
        assert!(state.players[0].attached_banners.iter().any(|b| {
            b.banner_id.as_str() == CARD_MYSTERIOUS_BOX && b.unit_instance_id.as_str() == UNIT_INST_0
        }));
    }

    // 4c. Maze combat entered solo (no unit allowed) disallows Option 0 even though player owns a unit.
    {
        let (mut state, mut undo) = setup_mysterious_box_combat(
            CARD_BANNER_OF_GLORY,
            &[ENEMY_PROWLERS],
            CombatPhase::Block,
            vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
        );
        {
            let combat = state.combat.as_mut().unwrap();
            combat.combat_context = CombatContext::MazeOrLabyrinth;
            combat.units_allowed = false;
            combat.allowed_unit_instance_id = None;
        }

        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !menu.actions.contains(&A::ResolveChoice { choice_index: 0 }),
            "Maze solo combat must not offer Option 0 banner attachment for excluded unit; legal={:?}",
            menu.actions
        );
        assert!(menu.actions.contains(&A::ResolveChoice { choice_index: 2 }));
    }

    // 4d. While resting (IS_RESTING), Option 0 banner attachment is disallowed even with a controlled unit.
    {
        let (mut state, mut undo) = setup_mysterious_box_game(
            CARD_BANNER_OF_GLORY,
            vec![make_unit(UNIT_INST_0, UNIT_PEASANTS, UnitState::Ready, false)],
        );
        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
        });
        state.players[0].flags.insert(PlayerFlags::IS_RESTING);

        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !menu.actions.contains(&A::ResolveChoice { choice_index: 0 }),
            "IS_RESTING must not offer Option 0 banner attachment; legal={:?}",
            menu.actions
        );
        assert_eq!(
            resolve_pending_choice(&mut state, 0, 0),
            Err(ResolveChoiceError::InvalidChoiceIndex)
        );
    }
}

#[test]
fn mysterious_box_banner_of_command_still_executes_influence_basic_with_zero_units() {
    let (mut state, mut undo) = setup_mysterious_box_game(CARD_BANNER_OF_COMMAND, Vec::new());
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let fame_before = state.players[0].fame;

    apply_first(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        menu.actions.contains(&A::ResolveChoice { choice_index: 0 }),
        "Banner of Command (GainInfluence 4) must still offer Option 0 during interaction with 0 units"
    );

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(state.players[0].influence_points, 4);
    assert_eq!(state.players[0].fame, fame_before + 1);
    assert_eq!(
        state.players[0]
            .mysterious_box_state
            .as_ref()
            .map(|b| b.used_as),
        Some(MysteriousBoxUsage::Basic)
    );
    assert!(state.players[0].attached_banners.is_empty());
}
