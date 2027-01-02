use mk_data::cards::{
    CARD_BOOK_OF_WISDOM, CARD_ENDLESS_BAG_OF_GOLD, CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_RAGE,
    CARD_REFRESHING_WALK, CARD_RUBY_RING, CARD_WOUND,
};
use mk_data::scenarios::{
    apply_higher_level_variant, full_conquest_2p, solo_conquest, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_SOLO_CONQUEST,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::action_pipeline::{apply_checked_action, CheckedApplyError};
use mk_engine::end_turn::{end_turn, EndTurnError};
use mk_engine::legal_actions::{enumerate_legal_actions_with_undo, interactive_player_id};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{Hero, SidewaysAs};
use mk_types::ids::CardId;
use mk_types::legal_action::{HigherLevelDraftAction, LegalAction};
use mk_types::pending::{ActivePending, ChoiceResolution, LevelUpRewardPhase};
use mk_types::state::{GameState, MysteriousBoxUsage, PlayerFlags};

fn apply_checked(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|err| {
        panic!("checked action {action:?} for player {player_idx} failed: {err:?}")
    });
}

fn apply_first(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    pred: impl Fn(&LegalAction) -> bool,
) -> LegalAction {
    let menu = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let action = menu
        .actions
        .into_iter()
        .find(&pred)
        .unwrap_or_else(|| {
            let all = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
            panic!("matching action not found for player {player_idx}; legal={all:?}")
        });
    apply_checked_action(state, undo, player_idx, &action, menu.epoch).unwrap_or_else(|err| {
        panic!("apply_first failed on {action:?} for player {player_idx}: {err:?}")
    });
    action
}

fn setup_solo_turn_with_box(hand: &[&str], artifact_deck: &[&str]) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Tovak);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    state.players[0].hand = hand.iter().copied().map(CardId::from).collect();
    state.decks.artifact_deck = artifact_deck.iter().copied().map(CardId::from).collect();
    state.decks.artifact_deck_initialized = true;
    undo.clear();
    (state, undo)
}

fn finish_higher_level_draft_with_box(state: &mut GameState, undo: &mut UndoStack) -> bool {
    let mut bought_box = false;
    for _ in 0..40 {
        match state.players[0].pending.active.clone() {
            Some(ActivePending::LevelUpReward(reward)) => match reward.phase {
                LevelUpRewardPhase::SelectSkill => {
                    apply_first(state, undo, 0, |a| {
                        matches!(a, LegalAction::ChooseLevelUpSkill { .. })
                    });
                }
                LevelUpRewardPhase::SelectAdvancedAction => {
                    apply_first(state, undo, 0, |a| {
                        matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
                    });
                }
            },
            Some(ActivePending::HigherLevelDraft(draft)) => {
                if draft.free_aas_remaining > 0 && !draft.drawn_aas.is_empty() {
                    apply_checked(
                        state,
                        undo,
                        0,
                        &LegalAction::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
                        },
                    );
                    continue;
                }
                if !bought_box {
                    let Some(idx) = draft
                        .drawn_artifacts
                        .iter()
                        .position(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
                    else {
                        return false;
                    };
                    let action = LegalAction::ResolveHigherLevelDraft {
                        action: HigherLevelDraftAction::BuyArtifact { index: idx },
                    };
                    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
                    if !legal.actions.contains(&action) {
                        return false;
                    }
                    apply_checked(state, undo, 0, &action);
                    bought_box = true;
                    continue;
                }
                apply_checked(
                    state,
                    undo,
                    0,
                    &LegalAction::ResolveHigherLevelDraft {
                        action: HigherLevelDraftAction::Finish,
                    },
                );
                return bought_box;
            }
            _ => break,
        }
    }
    bought_box
}

#[test]
fn mysterious_box_unused_as_first_card_clears_played_flag_and_blocks_end_turn() {
    let (mut state, mut undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_RUBY_RING, CARD_ENDLESS_BAG_OF_GOLD],
    );

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN),
        "PLAYED_CARD_FROM_HAND_THIS_TURN must stay deferred while MysteriousBoxUse choice is pending"
    );
    assert_eq!(state.players[0].cards_played_this_turn, 0);

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );

    let box_state = state.players[0]
        .mysterious_box_state
        .as_ref()
        .expect("mysterious_box_state must stay active until end-of-turn cleanup");
    assert_eq!(box_state.used_as, MysteriousBoxUsage::Unused);
    assert_eq!(box_state.revealed_artifact_id.as_str(), CARD_RUBY_RING);
    assert!(
        !box_state.played_card_from_hand_before_play,
        "played_card_from_hand_before_play must record pre-play state (false)"
    );
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN),
        "returning Mysterious Box unused must not leave PLAYED_CARD_FROM_HAND_THIS_TURN set"
    );
    assert_eq!(state.players[0].cards_played_this_turn, 0);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::EndTurn),
        "EndTurn must not be legal after returning Mysterious Box unused as the first card"
    );
    let err = apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, legal.epoch);
    assert!(matches!(err, Err(CheckedApplyError::ActionNotLegal)));
    assert!(
        matches!(
            end_turn(&mut state.clone(), 0),
            Err(EndTurnError::MinimumTurnRequirementNotMet)
        ),
        "direct end_turn must enforce parity with legal action enumeration"
    );

    // Playing another card later in the same turn satisfies §5a and returns Box to hand at EndTurn.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 1);

    let legal_after_march = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_after_march.actions.contains(&LegalAction::EndTurn));
    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);

    assert!(state.players[0].mysterious_box_state.is_none());
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
        "unused Mysterious Box must return to hand at EndTurn"
    );
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
    assert_eq!(
        state.decks.artifact_deck,
        vec![
            CardId::from(CARD_ENDLESS_BAG_OF_GOLD),
            CardId::from(CARD_RUBY_RING),
        ]
    );
}

#[test]
fn mysterious_box_unused_from_setup_solo_conquest_matches_control() {
    let (seed, base_state, base_undo) = (1..500)
        .find_map(|seed| {
            let mut cfg = solo_conquest();
            apply_higher_level_variant(&mut cfg, 6, None).unwrap();
            let mut state =
                create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST);
            place_initial_tiles(&mut state);
            let mut undo = UndoStack::new();
            if !finish_higher_level_draft_with_box(&mut state, &mut undo) {
                return None;
            }
            let has_box = state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX);
            let has_other_playable = state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() != CARD_MYSTERIOUS_BOX && c.as_str() != CARD_WOUND);
            if !has_box || !has_other_playable {
                return None;
            }
            apply_checked(
                &mut state,
                &mut undo,
                0,
                &LegalAction::SelectTactic {
                    tactic_id: TACTIC_GREAT_START.into(),
                },
            );
            Some((seed, state, undo))
        })
        .expect("Solo Conquest L6 HigherLevelDraft seed with Mysterious Box in Turn 1 hand");

    // Control 1: fresh turn with 0 cards played cannot EndTurn.
    let fresh_menu = enumerate_legal_actions_with_undo(&base_state, 0, &base_undo);
    assert!(
        !fresh_menu.actions.contains(&LegalAction::EndTurn),
        "seed {seed}: fresh turn cannot EndTurn"
    );

    // Regression branch: Mysterious Box first -> Unused still cannot EndTurn.
    let (mut unused_state, mut unused_undo) = (base_state.clone(), base_undo.clone());
    apply_first(&mut unused_state, &mut unused_undo, 0, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(
        &mut unused_state,
        &mut unused_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );
    let unused_menu = enumerate_legal_actions_with_undo(&unused_state, 0, &unused_undo);
    assert!(
        !unused_menu.actions.contains(&LegalAction::EndTurn),
        "seed {seed}: Unused Mysterious Box as first card must not offer EndTurn"
    );
    assert!(!unused_state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(unused_state.players[0].cards_played_this_turn, 0);

    // Control 2: Playing another card first THEN Mysterious Box Unused legally allows EndTurn.
    let (mut ctrl_state, mut ctrl_undo) = (base_state, base_undo);
    let revealed = ctrl_state.decks.artifact_deck[0].clone();
    apply_first(&mut ctrl_state, &mut ctrl_undo, 0, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() != CARD_MYSTERIOUS_BOX
        )
    });
    apply_first(&mut ctrl_state, &mut ctrl_undo, 0, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(
        &mut ctrl_state,
        &mut ctrl_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );
    assert!(ctrl_state.players[0]
        .mysterious_box_state
        .as_ref()
        .unwrap()
        .played_card_from_hand_before_play);
    assert!(ctrl_state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(ctrl_state.players[0].cards_played_this_turn, 1);

    apply_checked(&mut ctrl_state, &mut ctrl_undo, 0, &LegalAction::EndTurn);
    assert!(ctrl_state.players[0]
        .hand
        .iter()
        .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX));
    assert_eq!(ctrl_state.players[0].discard.len(), 1);
    assert_eq!(ctrl_state.decks.artifact_deck.last(), Some(&revealed));
}

#[test]
fn mysterious_box_unused_after_basic_card_preserves_played_flag_and_count() {
    let (mut state, mut undo) = setup_solo_turn_with_box(
        &[CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_RAGE],
        &[CARD_RUBY_RING],
    );

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );

    let box_state = state.players[0].mysterious_box_state.as_ref().unwrap();
    assert_eq!(box_state.used_as, MysteriousBoxUsage::Unused);
    assert!(box_state.played_card_from_hand_before_play);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(
        state.players[0].cards_played_this_turn, 1,
        "unused Mysterious Box must not inflate cards_played_this_turn"
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::EndTurn));
    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);

    assert!(state.players[0]
        .hand
        .iter()
        .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX));
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
    assert_eq!(state.decks.artifact_deck, vec![CardId::from(CARD_RUBY_RING)]);
}

#[test]
fn mysterious_box_unused_allows_standard_rest_and_slow_recovery_then_end_turn() {
    // Standard Rest after Unused Mysterious Box
    let (mut std_state, mut std_undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_RUBY_RING],
    );
    apply_checked(
        &mut std_state,
        &mut std_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut std_state,
        &mut std_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );
    let menu = enumerate_legal_actions_with_undo(&std_state, 0, &std_undo);
    assert!(!menu.actions.contains(&LegalAction::EndTurn));
    assert!(menu.actions.contains(&LegalAction::DeclareRest));

    apply_checked(&mut std_state, &mut std_undo, 0, &LegalAction::DeclareRest);
    apply_checked(
        &mut std_state,
        &mut std_undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
    );
    apply_checked(&mut std_state, &mut std_undo, 0, &LegalAction::EndTurn);
    assert!(std_state.players[0]
        .hand
        .iter()
        .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX));
    assert_eq!(std_state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
    assert_eq!(
        std_state.decks.artifact_deck,
        vec![CardId::from(CARD_RUBY_RING)]
    );

    // Slow Recovery when only Wound remains in hand after Unused Mysterious Box
    let (mut slow_state, mut slow_undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_WOUND],
        &[CARD_RUBY_RING],
    );
    apply_checked(
        &mut slow_state,
        &mut slow_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut slow_state,
        &mut slow_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );
    let slow_menu = enumerate_legal_actions_with_undo(&slow_state, 0, &slow_undo);
    assert!(!slow_menu.actions.contains(&LegalAction::EndTurn));
    assert!(slow_menu.actions.contains(&LegalAction::DeclareRest));

    apply_checked(&mut slow_state, &mut slow_undo, 0, &LegalAction::DeclareRest);
    apply_checked(
        &mut slow_state,
        &mut slow_undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
    );
    apply_checked(&mut slow_state, &mut slow_undo, 0, &LegalAction::EndTurn);
    assert!(slow_state.players[0]
        .hand
        .iter()
        .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX));
    assert_eq!(slow_state.players[0].discard, vec![CardId::from(CARD_WOUND)]);
    assert_eq!(
        slow_state.decks.artifact_deck,
        vec![CardId::from(CARD_RUBY_RING)]
    );
}

#[test]
fn mysterious_box_basic_and_powered_set_played_flag_and_allow_end_turn() {
    // Option 0: Basic as first card
    let (mut basic_state, mut basic_undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_RUBY_RING],
    );
    let fame_before = basic_state.players[0].fame;
    apply_checked(
        &mut basic_state,
        &mut basic_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut basic_state,
        &mut basic_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    let basic_box = basic_state.players[0].mysterious_box_state.as_ref().unwrap();
    assert_eq!(basic_box.used_as, MysteriousBoxUsage::Basic);
    assert!(!basic_box.played_card_from_hand_before_play);
    assert!(basic_state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(basic_state.players[0].cards_played_this_turn, 1);
    assert_eq!(
        basic_state.players[0].fame,
        fame_before + 2,
        "Ruby Ring basic (+1) + Mysterious Box use (+1)"
    );
    assert!(enumerate_legal_actions_with_undo(&basic_state, 0, &basic_undo)
        .actions
        .contains(&LegalAction::EndTurn));
    apply_checked(&mut basic_state, &mut basic_undo, 0, &LegalAction::EndTurn);
    assert_eq!(
        basic_state.players[0].discard,
        vec![CardId::from(CARD_MYSTERIOUS_BOX)]
    );
    assert!(basic_state.players[0].removed_cards.is_empty());
    assert_eq!(
        basic_state.decks.artifact_deck,
        vec![CardId::from(CARD_RUBY_RING)]
    );

    // Option 1: Powered as first card
    let (mut pow_state, mut pow_undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_RUBY_RING],
    );
    let pow_fame_before = pow_state.players[0].fame;
    apply_checked(
        &mut pow_state,
        &mut pow_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut pow_state,
        &mut pow_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    let pow_box = pow_state.players[0].mysterious_box_state.as_ref().unwrap();
    assert_eq!(pow_box.used_as, MysteriousBoxUsage::Powered);
    assert!(!pow_box.played_card_from_hand_before_play);
    assert!(pow_state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(pow_state.players[0].cards_played_this_turn, 1);
    assert_eq!(pow_state.players[0].fame, pow_fame_before + 1);
    assert!(enumerate_legal_actions_with_undo(&pow_state, 0, &pow_undo)
        .actions
        .contains(&LegalAction::EndTurn));
    apply_checked(&mut pow_state, &mut pow_undo, 0, &LegalAction::EndTurn);
    assert_eq!(
        pow_state.players[0].removed_cards,
        vec![CardId::from(CARD_MYSTERIOUS_BOX)]
    );
    assert!(pow_state.players[0].discard.is_empty());
    assert_eq!(
        pow_state.decks.artifact_deck,
        vec![CardId::from(CARD_RUBY_RING)]
    );

    // Nested-choice revealed artifact (Book of Wisdom) sets PLAYED_CARD_FROM_HAND_THIS_TURN
    // immediately when Option 0 is chosen (before the nested choice completes).
    let (mut nested_state, mut nested_undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_BOOK_OF_WISDOM],
    );
    nested_state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    apply_checked(
        &mut nested_state,
        &mut nested_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut nested_state,
        &mut nested_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert!(nested_state.players[0].pending.has_active());
    assert!(nested_state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(nested_state.players[0].cards_played_this_turn, 1);

    // Playing March FIRST then Mysterious Box Basic increments cards_played_this_turn to 2.
    let (mut two_state, mut two_undo) = setup_solo_turn_with_box(
        &[CARD_MARCH, CARD_MYSTERIOUS_BOX],
        &[CARD_RUBY_RING],
    );
    apply_checked(
        &mut two_state,
        &mut two_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    apply_checked(
        &mut two_state,
        &mut two_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut two_state,
        &mut two_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert!(two_state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(two_state.players[0].cards_played_this_turn, 2);
}

#[test]
fn mysterious_box_sideways_as_first_card_satisfies_minimum_turn_requirement() {
    let (mut state, mut undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_RUBY_RING],
    );

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
            sideways_as: SidewaysAs::Move,
        },
    );

    assert!(state.players[0].mysterious_box_state.is_none());
    assert_eq!(state.decks.artifact_deck, vec![CardId::from(CARD_RUBY_RING)]);
    assert!(undo.can_undo(), "sideways play reveals nothing and stays reversible");
    assert_eq!(state.players[0].move_points, 1);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 1);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::EndTurn));
    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);

    assert_eq!(
        state.players[0].discard,
        vec![CardId::from(CARD_MYSTERIOUS_BOX)]
    );
    assert!(!state.players[0]
        .hand
        .iter()
        .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX));
}

#[test]
fn mysterious_box_undo_round_trips_unused_and_basic_flags_and_counts() {
    let (mut state, mut undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_RUBY_RING],
    );

    // Reveal checkpoints undo so the player cannot undo back to before seeing the top artifact.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    assert!(!undo.can_undo(), "reveal must checkpoint undo");
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(c.resolution, ChoiceResolution::MysteriousBoxUse { .. })
    ));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 0);

    // Choose Unused (Option 2), then Undo back to the choice prompt.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );
    assert!(undo.can_undo());
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 0);
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::EndTurn));

    apply_checked(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert!(!undo.can_undo(), "cannot undo past the reveal checkpoint");
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(c.resolution, ChoiceResolution::MysteriousBoxUse { .. })
    ));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 0);

    // Choose Basic (Option 0), verify flags/EndTurn become legal, then Undo back to prompt.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert!(undo.can_undo());
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 1);
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::EndTurn));

    apply_checked(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert!(!undo.can_undo());
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 0);
    assert_eq!(
        state.players[0].mysterious_box_state.as_ref().unwrap().used_as,
        MysteriousBoxUsage::Unused
    );

    // Choose Unused again: EndTurn must remain blocked.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert_eq!(state.players[0].cards_played_this_turn, 0);
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::EndTurn));
}

#[test]
fn mysterious_box_unused_does_not_reopen_turn_start_announce_end_of_round() {
    let mut state = create_multiplayer_game(
        7,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    for _ in 0..2 {
        let selector_id = interactive_player_id(&state).unwrap().clone();
        let selector_idx = state
            .players
            .iter()
            .position(|p| p.id == selector_id)
            .unwrap();
        let tactic_id = if selector_idx == 0 {
            TACTIC_EARLY_BIRD
        } else {
            TACTIC_GREAT_START
        };
        apply_checked(
            &mut state,
            &mut undo,
            selector_idx,
            &LegalAction::SelectTactic {
                tactic_id: tactic_id.into(),
            },
        );
    }

    state.players[0].deck.clear();
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_MARCH)];
    state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];
    state.decks.artifact_deck_initialized = true;
    undo.clear();

    // Control: at turn start with empty deck, AnnounceEndOfRound is legal.
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::AnnounceEndOfRound));

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::EndTurn));
    assert!(
        !legal.actions.contains(&LegalAction::AnnounceEndOfRound),
        "revealing Mysterious Box leaves turn start even when returned unused"
    );
}

#[test]
fn mysterious_box_unused_preserves_other_minimum_turn_requirement_flags() {
    let (mut state, mut undo) = setup_solo_turn_with_box(
        &[CARD_MYSTERIOUS_BOX, CARD_MARCH],
        &[CARD_RUBY_RING],
    );
    state.players[0]
        .flags
        .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
    );

    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::EndTurn));
}
