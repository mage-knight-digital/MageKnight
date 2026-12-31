use mk_data::cards::{
    CARD_BLOOD_RAGE, CARD_DIAMOND_RING, CARD_EMERALD_RING, CARD_FIREBALL, CARD_IMPROVISATION,
    CARD_MARCH, CARD_MIND_READ, CARD_RAGE, CARD_RUBY_RING, CARD_SAPPHIRE_RING, CARD_WOUND,
};
use mk_data::tactics::TACTIC_PREPARATION;
use mk_engine::{
    action_pipeline::apply_legal_action,
    client_state::to_client_state,
    determinize::determinize_state,
    effect_queue::{resolve_pending_choice, EffectQueue},
    legal_actions::{enumerate_legal_actions_with_undo, interactive_player_id},
    setup::create_two_player_game,
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{BasicManaColor, Hero, ManaColor, RoundPhase, TimeOfDay},
    events::GameEvent,
    ids::{CardId, PlayerId, TacticId},
    legal_action::LegalAction,
    pending::{
        ActivePending, ChoiceResolution, ContinuationEntry, PendingChoice, PendingTacticDecision,
    },
    rng::RngState,
    state::{ManaToken, ManaTokenSource},
};

fn token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Crystal,
        cannot_power_spells: false,
    }
}

fn choice_actions(state: &mk_types::state::GameState, player_idx: usize, undo: &UndoStack) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, player_idx, undo)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .collect()
}

fn create_n_player_game(heroes: &[Hero]) -> mk_types::state::GameState {
    assert!(heroes.len() >= 2);
    let mut state = create_two_player_game(42, heroes[0], heroes[1]);
    for (idx, &hero) in heroes.iter().enumerate().skip(2) {
        let mut p = state.players[1].clone();
        p.id = PlayerId::from(format!("player_{idx}"));
        p.hero = hero;
        p.hand.clear();
        p.discard.clear();
        p.deck.clear();
        state.turn_order.push(p.id.clone());
        state.players.push(p);
    }
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state
}

#[test]
fn mind_steal_forces_rival_discard_and_allows_stealing_action_card() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
    state.players[0].pure_mana = vec![token(ManaColor::White), token(ManaColor::Black)];
    state.players[0].crystals.red = 3;
    state.players[1].hand = vec![
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .expect("Mind Steal should be playable");

    // All 4 basic colors (Red, Blue, Green, White) must be offered even when Red is at 3.
    let color_actions = choice_actions(&state, 0, &undo);
    assert_eq!(color_actions.len(), 4, "all 4 colors must be selectable");

    // Pick Red (index 0): P0 overflows to a Red mana token, and P1 must choose between Fireball and Rage.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .expect("choosing Red should succeed");

    assert_eq!(state.players[0].crystals.red, 3);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    assert!(!undo.can_undo(), "inspecting rival hands must checkpoint undo");
    assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));

    // P1 discards Rage (index 1 of matching [Fireball, Rage]).
    let epoch = state.action_epoch;
    let discard_res = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .expect("rival discard should succeed");

    let discard_desc = discard_res.events.iter().find_map(|ev| match ev {
        GameEvent::ChoiceResolved {
            player_id,
            chosen_description,
            ..
        } if *player_id == state.players[1].id => chosen_description.as_deref(),
        _ => None,
    });
    assert_eq!(
        discard_desc,
        Some("Discard Rage"),
        "public event must disclose only the chosen discarded card"
    );

    assert!(state.players[1].discard.contains(&CardId::from(CARD_RAGE)));
    assert_eq!(interactive_player_id(&state), Some(&state.players[0].id));

    // P0 steals Rage (option 1; option 0 is Skip).
    let steal_actions = choice_actions(&state, 0, &undo);
    assert_eq!(steal_actions.len(), 2);
    let caster_client = to_client_state(&state, &state.players[0].id);
    assert_eq!(
        caster_client.players[0].pending.as_ref().unwrap().options,
        vec!["Skip", "Steal Rage"]
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .expect("stealing Rage should succeed");

    assert!(state.players[0].hand.contains(&CardId::from(CARD_RAGE)));
    assert!(!state.players[1].discard.contains(&CardId::from(CARD_RAGE)));
}

#[test]
fn mind_steal_discarding_spell_grants_no_steal_prompt() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
    state.players[0].pure_mana = vec![token(ManaColor::White), token(ManaColor::Black)];
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    // Pick Red (index 0).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    // P1 discards Fireball (Spell, index 0) instead of Rage (Action).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    assert!(state.players[1].discard.contains(&CardId::from(CARD_FIREBALL)));
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].hand.is_empty());
}

#[test]
fn mind_steal_skip_leaves_discarded_action_in_rival_discard() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
    state.players[0].pure_mana = vec![token(ManaColor::White), token(ManaColor::Black)];
    state.players[1].hand = vec![CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    // Auto-discards P1's single matching Action card (Rage) and prompts P0 to steal or skip.
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(!undo.can_undo(), "auto-discard still exposes hidden info and must checkpoint");
    assert!(res.events.iter().any(|ev| matches!(
        ev,
        GameEvent::ChoiceResolved {
            player_id,
            chosen_description: Some(desc),
            ..
        } if *player_id == state.players[1].id && desc == "Discard Rage"
    )));

    // Option 0 = Skip.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.is_empty());
    assert!(state.players[1].discard.contains(&CardId::from(CARD_RAGE)));
}

#[test]
fn colored_ring_artifacts_do_not_satisfy_mind_read_and_trigger_hand_reveal() {
    let cases = [
        (0usize, CARD_RUBY_RING),
        (1usize, CARD_SAPPHIRE_RING),
        (2usize, CARD_EMERALD_RING),
        (3usize, CARD_DIAMOND_RING),
    ];
    for (color_index, ring_id) in cases {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.time_of_day = TimeOfDay::Day;
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
        state.players[0].pure_mana = vec![token(ManaColor::White)];
        state.players[1].hand = vec![CardId::from(ring_id), CardId::from(CARD_WOUND)];

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MIND_READ),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        let res = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice {
                choice_index: color_index,
            },
            epoch,
        )
        .unwrap();

        assert!(!undo.can_undo(), "hand reveal must checkpoint undo");
        assert!(
            state.players[1].hand.contains(&CardId::from(ring_id)),
            "artifact {ring_id} must NOT be discarded by Mind Read"
        );
        assert!(state.players[1].discard.is_empty());
        assert!(
            res.events.iter().any(|ev| matches!(
                ev,
                GameEvent::HandRevealed { player_id, cards }
                    if *player_id == state.players[1].id
                        && cards == &vec![CardId::from(ring_id), CardId::from(CARD_WOUND)]
            )),
            "expected HandRevealed for {ring_id}"
        );
    }
}

#[test]
fn duplicate_single_distinct_matching_card_auto_discards_without_prompt() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
    state.players[0].pure_mana = vec![token(ManaColor::White)];
    state.players[1].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    assert!(!state.players[1].pending.has_active());
    assert_eq!(state.players[1].hand.len(), 1);
    assert_eq!(state.players[1].discard, vec![CardId::from(CARD_RAGE)]);
    assert!(!undo.can_undo());
}

#[test]
fn four_player_sequential_handoff_preserves_continuation_and_turn_routing() {
    let mut state = create_n_player_game(&[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand.clear();
    // P1: 2 distinct Red Actions -> blocks on P1.
    state.players[1].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_IMPROVISATION)];
    // P2: 0 Red cards -> emits HandRevealed.
    state.players[2].hand = vec![CardId::from(CARD_MARCH)];
    // P3: 2 distinct Red cards (Action + Spell) -> blocks on P3.
    state.players[3].hand = vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_FIREBALL)];

    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::MindRead { powered: true },
        Some(CardId::from(CARD_MIND_READ)),
    );
    queue.push(CardEffect::GainMove { amount: 2 }, None);
    let mk_engine::effect_queue::DrainResult::NeedsChoice {
        options,
        continuation,
        resolution,
    } = queue.drain(&mut state, 0)
    else {
        panic!("expected MindReadColorSelect");
    };
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MIND_READ)),
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation: continuation
            .into_iter()
            .map(|q| ContinuationEntry {
                effect: q.effect,
                source_card_id: q.source_card_id,
            })
            .collect(),
        movement_bonus_applied: false,
        resolution,
    }));

    // Step 1: P0 picks Red (index 0) -> pauses on P1.
    resolve_pending_choice(&mut state, 0, 0).unwrap();
    assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));
    assert!(!state.players[0].pending.has_active());

    // Step 2: P1 discards Rage (index 0) -> P2 auto-reveals -> pauses on P3.
    resolve_pending_choice(&mut state, 1, 0).unwrap();
    assert!(state.event_buffer.iter().any(|ev| matches!(
        ev,
        GameEvent::HandRevealed { player_id, cards }
            if *player_id == state.players[2].id && cards == &vec![CardId::from(CARD_MARCH)]
    )));
    assert_eq!(interactive_player_id(&state), Some(&state.players[3].id));

    // Step 3: P3 discards Blood Rage (index 0, Action) -> pauses on P0 for MindStealSelect.
    resolve_pending_choice(&mut state, 3, 0).unwrap();
    assert_eq!(interactive_player_id(&state), Some(&state.players[0].id));
    let Some(ActivePending::Choice(steal_choice)) = &state.players[0].pending.active else {
        panic!("expected MindStealSelect on P0");
    };
    assert_eq!(steal_choice.options.len(), 3); // Skip, Rage, Blood Rage

    // Step 4: P0 steals Blood Rage (index 2) -> continuation GainMove(2) runs!
    resolve_pending_choice(&mut state, 0, 2).unwrap();
    assert_eq!(state.players[0].move_points, 2);
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_BLOOD_RAGE)]);
    assert!(state.players[1].discard.contains(&CardId::from(CARD_RAGE)));
    assert!(!state.players[3].discard.contains(&CardId::from(CARD_BLOOD_RAGE)));
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn rival_turn_start_tactic_is_stashed_and_restored_unless_pvp_defender() {
    // Non-PvP rival: Preparation is stashed during MindReadRivalDiscard and restored afterward.
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
    state.players[0].pure_mana = vec![token(ManaColor::White)];
    state.players[1].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_FIREBALL)];
    let prep_pending = ActivePending::TacticDecision(PendingTacticDecision::Preparation {
        deck_snapshot: vec![CardId::from(CARD_MARCH)],
    });
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_PREPARATION));
    state.players[1].pending.active = Some(prep_pending.clone());

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MindReadRivalDiscard { .. },
            ..
        }))
    ));
    assert!(state.players[1].pending.stashed_turn_start_pending.is_some());

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        &state.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation { deck_snapshot }))
            if deck_snapshot == &vec![CardId::from(CARD_MARCH)]
    ));
    assert!(state.players[1].pending.stashed_turn_start_pending.is_none());

    // PvP defender: stashed tactic MUST remain stashed until PvP ends.
    let mut pvp_state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    pvp_state.round_phase = RoundPhase::PlayerTurns;
    pvp_state.players[1].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_FIREBALL)];
    pvp_state.players[1].pending.stashed_turn_start_pending = Some(Box::new(prep_pending));
    let coord = pvp_state.players[1].position.unwrap();
    mk_engine::pvp::enter_pvp_combat(&mut pvp_state, 0, 1, coord, None, false);
    pvp_state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MIND_READ)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 2],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MindReadRivalDiscard {
            caster_idx: 0,
            color: BasicManaColor::Red,
            powered: false,
            eligible_hand_indices: vec![0, 1],
            remaining_rival_indices: Vec::new(),
            discarded_action_cards: Vec::new(),
            caster_source_card_id: Some(CardId::from(CARD_MIND_READ)),
            caster_continuation: Vec::new(),
        },
    }));

    resolve_pending_choice(&mut pvp_state, 1, 0).unwrap();
    assert!(
        pvp_state.players[1].pending.active.is_none(),
        "PvP defender's turn-start tactic must stay stashed during PvP"
    );
    assert!(matches!(
        pvp_state.players[1]
            .pending
            .stashed_turn_start_pending
            .as_deref(),
        Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation { deck_snapshot }))
            if deck_snapshot == &vec![CardId::from(CARD_MARCH)]
    ));
}

#[test]
fn rival_discard_redacts_options_for_caster_and_stays_fixed_under_determinization() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
    state.players[0].pure_mana = vec![token(ManaColor::White)];
    state.players[1].hand = vec![
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_MARCH),
    ];
    state.players[1].deck = vec![CardId::from(CARD_WOUND), CardId::from(CARD_BLOOD_RAGE)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    // Caster view MUST hide rival's matching options and hand cards.
    let caster_view = to_client_state(&state, &state.players[0].id);
    let p1_pending_for_caster = caster_view.players[1].pending.as_ref().unwrap();
    assert!(
        p1_pending_for_caster.options.is_empty(),
        "caster must not see rival's MindReadRivalDiscard options"
    );
    assert!(caster_view.players[1].hand.is_empty());

    // Rival view exposes matching card labels.
    let rival_view = to_client_state(&state, &state.players[1].id);
    let p1_pending_for_rival = rival_view.players[1].pending.as_ref().unwrap();
    assert_eq!(
        p1_pending_for_rival.options,
        vec!["Discard Fireball", "Discard Rage"]
    );

    // Determinization from caster's perspective must keep P1's hand fixed so choice indices stay valid.
    let original_p1_hand = state.players[1].hand.clone();
    let mut rng = RngState::new(99);
    let det = determinize_state(&state, 0, &mut rng);
    assert_eq!(det.players[1].hand, original_p1_hand);
}

#[test]
fn mind_read_rival_discard_rejects_stale_non_matching_hand_index_without_mutating() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MIND_READ)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 2],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MindReadRivalDiscard {
            caster_idx: 0,
            color: BasicManaColor::Red,
            powered: false,
            eligible_hand_indices: vec![0, 1],
            remaining_rival_indices: Vec::new(),
            discarded_action_cards: Vec::new(),
            caster_source_card_id: Some(CardId::from(CARD_MIND_READ)),
            caster_continuation: Vec::new(),
        },
    }));

    let err = resolve_pending_choice(&mut state, 1, 0).expect_err("stale non-red index must fail");
    assert!(matches!(
        err,
        mk_engine::effect_queue::ResolveChoiceError::InternalError(_)
    ));
    assert_eq!(
        state.players[1].hand,
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)]
    );
    assert!(state.players[1].discard.is_empty());
    assert!(state.players[1].pending.has_active());
}
