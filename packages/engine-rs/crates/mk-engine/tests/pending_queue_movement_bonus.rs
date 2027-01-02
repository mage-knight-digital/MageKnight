//! Regression and control tests for preserving `movement_bonus_applied` across
//! custom pendings in `PendingQueue` (Issue #1944).

use mk_data::cards::{
    CARD_BRAEVALAR_DRUIDIC_PATHS, CARD_CHILLING_STARE, CARD_DETERMINATION, CARD_IMPROVISATION,
    CARD_LEARNING, CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_RAGE, CARD_SONG_OF_WIND, CARD_STAMINA,
    CARD_STOUT_RESOLVE, CARD_SWIFTNESS, CARD_WOLFHAWK_TIRELESSNESS,
};
use mk_data::scenarios::{first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE};
use mk_data::skills::SKILL_TOVAK_MANA_OVERLOAD;
use mk_data::tactics::TACTIC_GREAT_START;
use mk_engine::{
    action_pipeline::apply_checked_action,
    effect_queue::{DrainResult, EffectQueue},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game_with_scenario, place_initial_tiles},
    state_key::{combat_transposition_key, turn_transposition_key},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, ManaColor},
    ids::{CardId, SkillId},
    legal_action::LegalAction as A,
    pending::{ActivePending, ChoiceResolution, ContinuationEntry, EffectMode, PendingChoice},
    scoring::ExpansionId,
    state::{
        GameState, InteractiveSkillPayload, InteractiveSkillPlacement, ManaToken, ManaTokenSource,
    },
};

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn legal_actions(state: &GameState, undo: &UndoStack) -> Vec<A> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let all = legal_actions(state, undo);
    all.iter()
        .find(|a| pred(a))
        .cloned()
        .unwrap_or_else(|| panic!("expected matching legal action; available: {all:?}"))
}

fn push_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn setup_solo_turn(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    let mut state = create_solo_game_with_scenario(seed, hero, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    (state, undo)
}

fn play_tirelessness_powered(state: &mut GameState, undo: &mut UndoStack) {
    let play_tire = find_checked(state, undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
    });
    checked(state, undo, &play_tire);
    assert_eq!(state.players[0].move_points, 4);
}

fn play_march_basic(state: &mut GameState, undo: &mut UndoStack) {
    let play_march = find_checked(state, undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    checked(state, undo, &play_march);
}

/// Play `Learning` Basic so `LearningDiscount` is active and both Move (0) and
/// Influence (1) are legally non-dominated in `DiscardForBonus` outside interaction.
fn play_learning_basic(state: &mut GameState, undo: &mut UndoStack) {
    let play_learning = find_checked(state, undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_LEARNING)
    });
    checked(state, undo, &play_learning);
}

fn find_hand_index(state: &GameState, target: &str) -> usize {
    state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == target)
        .unwrap_or_else(|| panic!("expected {target} in hand: {:?}", state.players[0].hand))
}

#[test]
fn tirelessness_powered_applies_once_on_maximal_effect_druidic_paths() {
    let (mut state, mut undo) = setup_solo_turn(330, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        CardId::from(CARD_MARCH),
    ];

    play_tirelessness_powered(&mut state, &mut undo);

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    let dp_idx = find_hand_index(&state, CARD_BRAEVALAR_DRUIDIC_PATHS);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: dp_idx },
    );

    // Copy 1 already applied Move 2 + Tirelessness 1 = +3 (total 7) before pausing on hex choice.
    assert_eq!(state.players[0].move_points, 7);
    assert!(state.players[0].pending.movement_bonus_applied);

    for _ in 0..3 {
        let pick_hex = find_checked(&state, &undo, |a| {
            matches!(a, A::ResolveHexCostReduction { .. })
        });
        checked(&mut state, &mut undo, &pick_hex);
    }

    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.continuation.is_empty());
    assert!(!state.players[0].pending.movement_bonus_applied);
    assert_eq!(
        state.players[0].move_points, 11,
        "Tirelessness powered must apply +1 once on Maximal Effect + Druidic Paths (4 + 2 + 1 + 2 + 2 = 11)"
    );

    // Subsequent separate Move card in the same turn must still receive its own +1 bonus.
    play_march_basic(&mut state, &mut undo);
    assert_eq!(state.players[0].move_points, 14);
}

#[test]
fn tirelessness_powered_applies_once_on_maximal_effect_druidic_paths_powered() {
    let (mut state, mut undo) = setup_solo_turn(332, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    push_token(&mut state, ManaColor::Red);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        CardId::from(CARD_MARCH),
    ];

    play_tirelessness_powered(&mut state, &mut undo);

    // Maximal Effect Powered (2x) throwing away Druidic Paths Powered (Move 4 + TerrainCostReduction).
    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    let dp_idx = find_hand_index(&state, CARD_BRAEVALAR_DRUIDIC_PATHS);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: dp_idx },
    );

    assert_eq!(state.players[0].move_points, 9);
    assert!(state.players[0].pending.movement_bonus_applied);

    for _ in 0..2 {
        let pick_terrain = find_checked(&state, &undo, |a| {
            matches!(a, A::ResolveTerrainCostReduction { .. })
        });
        checked(&mut state, &mut undo, &pick_terrain);
    }

    assert!(state.players[0].pending.active.is_none());
    assert!(!state.players[0].pending.movement_bonus_applied);
    assert_eq!(
        state.players[0].move_points, 13,
        "Maximal Effect Powered + Druidic Paths Powered: 4 + (4+1) + 4 = 13"
    );

    play_march_basic(&mut state, &mut undo);
    assert_eq!(state.players[0].move_points, 16);
}

#[test]
fn tirelessness_powered_applies_once_on_maximal_effect_stout_resolve() {
    let (mut state, mut undo) = setup_solo_turn(331, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_STOUT_RESOLVE),
        CardId::from(CARD_MARCH),
    ];

    play_tirelessness_powered(&mut state, &mut undo);

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: sr_idx },
    );

    assert!(!state.players[0].pending.movement_bonus_applied);

    for copy in 0..3 {
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        if copy < 2 {
            assert!(state.players[0].pending.movement_bonus_applied);
        }
    }

    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.continuation.is_empty());
    assert!(!state.players[0].pending.movement_bonus_applied);
    assert_eq!(
        state.players[0].move_points, 11,
        "Tirelessness powered must apply +1 once on Maximal Effect + Stout Resolve (4 + 2 + 1 + 2 + 2 = 11)"
    );

    // Subsequent separate Move card in the same turn must still receive its own +1 bonus.
    play_march_basic(&mut state, &mut undo);
    assert_eq!(state.players[0].move_points, 14);
}

#[test]
fn tirelessness_powered_applies_once_on_maximal_effect_stout_resolve_powered_with_discards() {
    let (mut state, mut undo) = setup_solo_turn(333, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    push_token(&mut state, ManaColor::Red);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_STOUT_RESOLVE),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_MARCH),
    ];

    play_tirelessness_powered(&mut state, &mut undo);

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: sr_idx },
    );

    // Copy 1: Move 3 + 1 discard (+2) + Tirelessness (+1) = +6 -> 10.
    checked(
        &mut state,
        &mut undo,
        &A::ResolveDiscardForBonus {
            choice_index: 0,
            discard_count: 1,
        },
    );
    assert_eq!(state.players[0].move_points, 10);
    assert!(state.players[0].pending.movement_bonus_applied);

    // Copy 2: Move 3 + 1 discard (+2) + no repeat Tirelessness (+0) = +5 -> 15.
    checked(
        &mut state,
        &mut undo,
        &A::ResolveDiscardForBonus {
            choice_index: 0,
            discard_count: 1,
        },
    );
    assert!(state.players[0].pending.active.is_none());
    assert!(!state.players[0].pending.movement_bonus_applied);
    assert_eq!(state.players[0].move_points, 15);

    // Remaining March still receives its own +1 bonus (2 + 1 = 3 -> 18).
    play_march_basic(&mut state, &mut undo);
    assert_eq!(state.players[0].move_points, 18);
}

#[test]
fn stout_resolve_under_maximal_effect_applies_bonus_on_later_move_and_survives_intervening_influence()
{
    // Case 1: Copy 1 = Influence 2, Copy 2 = Move 2 (+1), Copy 3 = Move 2 (+0) => Move 9.
    {
        let (mut state, mut undo) = setup_solo_turn(334, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_LEARNING),
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_STOUT_RESOLVE),
            CardId::from(CARD_MARCH),
        ];

        play_learning_basic(&mut state, &mut undo);
        let inf_after_learning = state.players[0].influence_points;
        play_tirelessness_powered(&mut state, &mut undo);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: sr_idx },
        );

        // Copy 1: Influence 2 -> movement_bonus_applied must remain false.
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 1,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 4);
        assert_eq!(state.players[0].influence_points, inf_after_learning + 2);
        assert!(!state.players[0].pending.movement_bonus_applied);

        // Copy 2: Move 2 -> receives Tirelessness +1 (4 + 3 = 7).
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 7);
        assert!(state.players[0].pending.movement_bonus_applied);

        // Copy 3: Move 2 -> no repeat bonus (7 + 2 = 9).
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 9);
        assert!(!state.players[0].pending.movement_bonus_applied);

        play_march_basic(&mut state, &mut undo);
        assert_eq!(state.players[0].move_points, 12);
    }

    // Case 2: Copy 1 = Move 2 (+1), Copy 2 = Influence 2, Copy 3 = Move 2 (+0) => Move 9.
    {
        let (mut state, mut undo) = setup_solo_turn(335, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_LEARNING),
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_STOUT_RESOLVE),
            CardId::from(CARD_MARCH),
        ];

        play_learning_basic(&mut state, &mut undo);
        let inf_after_learning = state.players[0].influence_points;
        play_tirelessness_powered(&mut state, &mut undo);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: sr_idx },
        );

        // Copy 1: Move 2 (+1) -> 7.
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 7);
        assert!(state.players[0].pending.movement_bonus_applied);

        // Copy 2: Influence 2 -> movement_bonus_applied must survive the non-Move copy.
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 1,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 7);
        assert_eq!(state.players[0].influence_points, inf_after_learning + 2);
        assert!(state.players[0].pending.movement_bonus_applied);

        // Copy 3: Move 2 (+0) -> 9.
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 9);
        assert!(!state.players[0].pending.movement_bonus_applied);

        play_march_basic(&mut state, &mut undo);
        assert_eq!(state.players[0].move_points, 12);
    }
}

#[test]
fn tirelessness_powered_applies_once_on_maximal_effect_song_of_wind_powered() {
    let (mut state, mut undo) = setup_solo_turn(336, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    push_token(&mut state, ManaColor::Red);
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_SONG_OF_WIND),
        CardId::from(CARD_MARCH),
    ];

    play_tirelessness_powered(&mut state, &mut undo);

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    let sow_idx = find_hand_index(&state, CARD_SONG_OF_WIND);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect {
            hand_index: sow_idx,
        },
    );

    // Copy 1 paused on SongOfWindLake (Blue mana available) after granting Move 2 + 1 = +3 (total 7).
    assert_eq!(state.players[0].move_points, 7);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref pc))
            if matches!(pc.resolution, ChoiceResolution::SongOfWindLake) && pc.movement_bonus_applied
    ));

    // Pay Blue mana for lake travel on Copy 1 -> Copy 2 runs with no Blue mana left and no repeat +1.
    checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
    assert!(state.players[0].pending.active.is_none());
    assert!(!state.players[0].pending.movement_bonus_applied);
    assert_eq!(
        state.players[0].move_points, 9,
        "Maximal Effect Powered + Song of Wind Powered: 4 + (2+1) + 2 = 9"
    );

    play_march_basic(&mut state, &mut undo);
    assert_eq!(state.players[0].move_points, 12);
}

#[test]
fn control_tirelessness_powered_applies_once_on_maximal_effect_march_and_improvisation() {
    // Control 1: Maximal Effect basic + March -> 4 + (2+1) + 2 + 2 = 11, then separate March -> 14.
    {
        let (mut state, mut undo) = setup_solo_turn(330, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
        ];

        play_tirelessness_powered(&mut state, &mut undo);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: 0 },
        );
        assert_eq!(state.players[0].move_points, 11);
        assert!(!state.players[0].pending.movement_bonus_applied);

        play_march_basic(&mut state, &mut undo);
        assert_eq!(state.players[0].move_points, 14);
    }

    // Control 2: Maximal Effect basic + Improvisation -> 4 + (3+1) + 3 + 3 = 14, then March -> 17.
    {
        let (mut state, mut undo) = setup_solo_turn(330, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_IMPROVISATION),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_DETERMINATION),
            CardId::from(CARD_MARCH),
        ];

        play_tirelessness_powered(&mut state, &mut undo);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let imp_idx = find_hand_index(&state, CARD_IMPROVISATION);
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect {
                hand_index: imp_idx,
            },
        );

        let mut choice_steps = 0;
        while state.players[0].pending.has_active() {
            checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
            choice_steps += 1;
            assert!(choice_steps <= 10, "unexpected infinite pending loop");
        }
        assert_eq!(state.players[0].move_points, 14);
        assert!(!state.players[0].pending.movement_bonus_applied);

        play_march_basic(&mut state, &mut undo);
        assert_eq!(state.players[0].move_points, 17);
    }
}

#[test]
fn nested_choice_and_custom_pending_preserve_movement_bonus_in_both_directions() {
    // Direction 1: GainMove(2) -> Decompose(dual-color -> nested Choice) -> GainMove(2).
    {
        let (mut state, mut undo) = setup_solo_turn(337, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_CHILLING_STARE),
            CardId::from(CARD_MARCH),
        ];

        play_tirelessness_powered(&mut state, &mut undo);

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainMove { amount: 2 },
            Some(CardId::from(CARD_MARCH)),
        );
        queue.push(
            CardEffect::Decompose {
                mode: EffectMode::Basic,
            },
            Some(CardId::from(CARD_MARCH)),
        );
        queue.push(
            CardEffect::GainMove { amount: 2 },
            Some(CardId::from(CARD_MARCH)),
        );
        assert!(matches!(
            queue.drain_with_undo(&mut state, 0, Some(&mut undo)),
            DrainResult::PendingSet
        ));
        assert_eq!(state.players[0].move_points, 7);
        assert!(state.players[0].pending.movement_bonus_applied);

        // Decomposing dual-color Chilling Stare installs a 2-color crystal Choice while
        // transferring the outer continuation AND movement_bonus_applied onto that Choice.
        let cs_idx = find_hand_index(&state, CARD_CHILLING_STARE);
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDecompose { hand_index: cs_idx },
        );
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::Choice(ref pc)) if pc.movement_bonus_applied
        ));
        assert!(!state.players[0].pending.movement_bonus_applied);

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert!(state.players[0].pending.active.is_none());
        assert!(!state.players[0].pending.movement_bonus_applied);
        assert_eq!(state.players[0].move_points, 9);

        play_march_basic(&mut state, &mut undo);
        assert_eq!(state.players[0].move_points, 12);
    }

    // Direction 2: Choice(GainMove(2) / GainInfluence(2)) -> TerrainCostReduction -> GainMove(2).
    {
        let (mut state, mut undo) = setup_solo_turn(338, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MARCH),
        ];

        play_tirelessness_powered(&mut state, &mut undo);

        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_MARCH)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainInfluence { amount: 2 },
            ],
            continuation: vec![
                ContinuationEntry {
                    effect: CardEffect::SelectHexForCostReduction {
                        reduction: -1,
                        minimum_cost: 2,
                    },
                    source_card_id: Some(CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)),
                },
                ContinuationEntry {
                    effect: CardEffect::GainMove { amount: 2 },
                    source_card_id: Some(CardId::from(CARD_MARCH)),
                },
            ],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));

        // Pick GainMove(2) -> applies Tirelessness (+1 -> Move 7), then pauses on TerrainCostReduction.
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].move_points, 7);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::TerrainCostReduction(_))
        ));
        assert!(state.players[0].pending.movement_bonus_applied);

        // Resolving TerrainCostReduction runs trailing GainMove(2) without a second +1 -> Move 9.
        let pick_hex = find_checked(&state, &undo, |a| {
            matches!(a, A::ResolveHexCostReduction { .. })
        });
        checked(&mut state, &mut undo, &pick_hex);
        assert!(state.players[0].pending.active.is_none());
        assert!(!state.players[0].pending.movement_bonus_applied);
        assert_eq!(state.players[0].move_points, 9);

        play_march_basic(&mut state, &mut undo);
        assert_eq!(state.players[0].move_points, 12);
    }
}

#[test]
fn undo_round_trip_across_custom_pending_restores_movement_bonus_applied() {
    // 1. Undo across Stout Resolve DiscardForBonus restores movement_bonus_applied: true -> false.
    {
        let (mut state, mut undo) = setup_solo_turn(339, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_LEARNING),
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_STOUT_RESOLVE),
            CardId::from(CARD_MARCH),
        ];

        play_learning_basic(&mut state, &mut undo);
        let inf_after_learning = state.players[0].influence_points;
        play_tirelessness_powered(&mut state, &mut undo);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: sr_idx },
        );

        // Resolve Copy 1 as Move -> move_points = 7, movement_bonus_applied = true.
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 7);
        assert!(state.players[0].pending.movement_bonus_applied);

        // Undo Copy 1 -> restored to move_points = 4, movement_bonus_applied = false.
        checked(&mut state, &mut undo, &A::Undo);
        assert_eq!(state.players[0].move_points, 4);
        assert!(!state.players[0].pending.movement_bonus_applied);
        assert_eq!(state.players[0].pending.continuation.len(), 2);

        // Now pivot Copy 1 to Influence 2, then Move 2 on Copies 2 and 3.
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 1,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 4);
        assert_eq!(state.players[0].influence_points, inf_after_learning + 2);
        assert!(!state.players[0].pending.movement_bonus_applied);

        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 7);
        assert!(state.players[0].pending.movement_bonus_applied);

        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
        assert_eq!(state.players[0].move_points, 9);
        assert!(!state.players[0].pending.movement_bonus_applied);

        play_march_basic(&mut state, &mut undo);
        assert_eq!(state.players[0].move_points, 12);
    }

    // 2. Undo across Druidic Paths ResolveHexCostReduction restores continuation & flag cleanly.
    {
        let (mut state, mut undo) = setup_solo_turn(340, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        ];

        play_tirelessness_powered(&mut state, &mut undo);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let dp_idx = find_hand_index(&state, CARD_BRAEVALAR_DRUIDIC_PATHS);
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: dp_idx },
        );
        assert_eq!(state.players[0].move_points, 7);

        let pick_hex = find_checked(&state, &undo, |a| {
            matches!(a, A::ResolveHexCostReduction { .. })
        });
        checked(&mut state, &mut undo, &pick_hex);
        assert_eq!(state.players[0].move_points, 9);

        checked(&mut state, &mut undo, &A::Undo);
        assert_eq!(state.players[0].move_points, 7);
        assert!(state.players[0].pending.movement_bonus_applied);
        assert_eq!(state.players[0].pending.continuation.len(), 2);

        for _ in 0..3 {
            let pick_hex = find_checked(&state, &undo, |a| {
                matches!(a, A::ResolveHexCostReduction { .. })
            });
            checked(&mut state, &mut undo, &pick_hex);
        }
        assert_eq!(state.players[0].move_points, 11);
        assert!(!state.players[0].pending.movement_bonus_applied);
    }
}

#[test]
fn mana_overload_with_maximal_effect_stout_resolve_preserves_movement_bonus_and_clears_flag() {
    let (mut state, mut undo) = setup_solo_turn(341, Hero::Wolfhawk);
    state.turn_number = 1;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    push_token(&mut state, ManaColor::Red);
    let owner_id = state.players[0].id.clone();
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id,
        placement_turn: 0,
        payload: InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red,
        },
    });
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_STOUT_RESOLVE),
        CardId::from(CARD_MARCH),
    ];

    play_tirelessness_powered(&mut state, &mut undo);

    // Paying Red mana for Maximal Effect Powered activates Mana Overload (Red).
    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    assert!(state.players[0].pending.mana_overload.is_some());

    let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: sr_idx },
    );

    // Copy 1: Move 3 + Tirelessness 1 = +4 (total 8).
    checked(
        &mut state,
        &mut undo,
        &A::ResolveDiscardForBonus {
            choice_index: 0,
            discard_count: 0,
        },
    );
    assert_eq!(state.players[0].move_points, 8);
    assert!(state.players[0].pending.movement_bonus_applied);

    // Copy 2: Move 3 (+0 Tirelessness) + Mana Overload (+4) = +7 (total 15, not 16).
    checked(
        &mut state,
        &mut undo,
        &A::ResolveDiscardForBonus {
            choice_index: 0,
            discard_count: 0,
        },
    );
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.mana_overload.is_none());
    assert!(!state.players[0].pending.movement_bonus_applied);
    assert_eq!(state.players[0].move_points, 15);

    play_march_basic(&mut state, &mut undo);
    assert_eq!(state.players[0].move_points, 18);
}

#[test]
fn pending_queue_serde_compat_mid_custom_pending_and_legacy_json() {
    let (mut state, mut undo) = setup_solo_turn(342, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_STOUT_RESOLVE),
    ];

    // Legacy JSON without `movement_bonus_applied` deserializes cleanly to false,
    // and false is omitted when serializing.
    let initial_json = serde_json::to_value(&state).unwrap();
    assert!(initial_json["players"][0]["pending"]
        .get("movement_bonus_applied")
        .is_none());
    let restored_legacy: GameState = serde_json::from_value(initial_json).unwrap();
    assert!(!restored_legacy.players[0].pending.movement_bonus_applied);

    play_tirelessness_powered(&mut state, &mut undo);
    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: sr_idx },
    );

    // Resolve Copy 1 -> movement_bonus_applied = true on PendingQueue.
    checked(
        &mut state,
        &mut undo,
        &A::ResolveDiscardForBonus {
            choice_index: 0,
            discard_count: 0,
        },
    );
    assert!(state.players[0].pending.movement_bonus_applied);

    // Serialize and restore mid-Maximal Effect, then finish Copies 2 and 3 on the restored state.
    let mid_json = serde_json::to_string(&state).unwrap();
    let mut restored: GameState = serde_json::from_str(&mid_json).unwrap();
    assert!(restored.players[0].pending.movement_bonus_applied);
    let mut restored_undo = UndoStack::new();
    for _ in 0..2 {
        checked(
            &mut restored,
            &mut restored_undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
    }
    assert_eq!(restored.players[0].move_points, 11);
    assert!(!restored.players[0].pending.movement_bonus_applied);
}

#[test]
fn transposition_key_distinguishes_pending_queue_movement_bonus_applied() {
    let (mut state, mut undo) = setup_solo_turn(343, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_STOUT_RESOLVE),
    ];

    play_tirelessness_powered(&mut state, &mut undo);
    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    let sr_idx = find_hand_index(&state, CARD_STOUT_RESOLVE);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: sr_idx },
    );

    let mut flagged = state.clone();
    flagged.players[0].pending.movement_bonus_applied = true;

    assert_ne!(
        turn_transposition_key(&state),
        turn_transposition_key(&flagged),
        "turn transposition key must distinguish PendingQueue.movement_bonus_applied"
    );
    assert_ne!(
        combat_transposition_key(&state),
        combat_transposition_key(&flagged),
        "combat transposition key must distinguish PendingQueue.movement_bonus_applied"
    );
}
