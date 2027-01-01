//! Pending labels retain the identity of the action they describe.
use mk_engine::{
    choice_description::describe_pending, choice_identity::option_action_identity,
    legal_actions::enumerate_legal_actions, setup::create_solo_game,
};
use mk_types::{
    enums::{Hero, RoundPhase},
    ids::{CardId, SkillId},
    legal_action::LegalAction,
    pending::{
        ActivePending, BookOfWisdomPhase, EffectMode, PendingBookOfWisdom,
        PendingCircletOfProficiency, PendingTacticDecision, PendingTomeOfAllSpells,
        PendingTraining, SubsetSelectionKind, SubsetSelectionState, TomeOfAllSpellsPhase,
    },
    state::GameState,
};
use mk_data::cards::{
    CARD_BOOK_OF_WISDOM, CARD_FIREBALL, CARD_FLAME_WALL, CARD_MANA_MELTDOWN, CARD_MARCH, CARD_RAGE,
    CARD_RESTORATION, CARD_TOME_OF_ALL_SPELLS, CARD_TRAINING, CARD_WOUND,
};
use mk_data::skills::{SKILL_ARYTHEA_DARK_NEGOTIATION, SKILL_ARYTHEA_DARK_PATHS};


fn label_and_legal(state: &GameState, position: usize, action: LegalAction) {
    let player = &state.players[0];
    let pending = player.pending.active.as_ref().unwrap();
    let description = describe_pending(pending, player, state);
    assert!(!description.options[position].label.is_empty());
    assert_eq!(description.options[position].action, Some(action.clone()));
    assert_eq!(
        option_action_identity(pending, player, position),
        Some(action.clone())
    );
    assert!(enumerate_legal_actions(state, 0).actions.contains(&action));
}

#[test]
fn banner_options_map_to_their_boolean_actions() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].pending.active = Some(ActivePending::BannerProtectionChoice);
    label_and_legal(
        &state,
        0,
        LegalAction::ResolveBannerProtection { remove_all: true },
    );
    label_and_legal(
        &state,
        1,
        LegalAction::ResolveBannerProtection { remove_all: false },
    );
    assert_eq!(
        option_action_identity(
            state.players[0].pending.active.as_ref().unwrap(),
            &state.players[0],
            2
        ),
        None
    );
}

#[test]
fn card_selection_labels_keep_hand_indexes_across_filtering() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0].pending.active = Some(ActivePending::Training(PendingTraining {
        source_card_id: CardId::from(CARD_TRAINING),
        mode: EffectMode::Basic,
        phase: BookOfWisdomPhase::SelectCard,
        thrown_card_color: None,
        available_offer_cards: Default::default(),
    }));
    label_and_legal(
        &state,
        1,
        LegalAction::ResolveTraining { selection_index: 1 },
    );
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::ResolveTraining { selection_index: 0 }));
    let pending = state.players[0].pending.active.as_ref().unwrap();
    assert_eq!(
        option_action_identity(pending, &state.players[0], 0),
        Some(LegalAction::ResolveTraining { selection_index: 0 })
    );
    state.players[0].pending.active = Some(ActivePending::BookOfWisdom(PendingBookOfWisdom {
        source_card_id: CardId::from(CARD_BOOK_OF_WISDOM),
        mode: EffectMode::Basic,
        phase: BookOfWisdomPhase::SelectCard,
        thrown_card_color: None,
        available_offer_cards: Default::default(),
    }));
    label_and_legal(
        &state,
        1,
        LegalAction::ResolveBookOfWisdom { selection_index: 1 },
    );
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::ResolveBookOfWisdom { selection_index: 0 }));
}

#[test]
fn mana_search_options_keep_subset_indexes_after_selection() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
        kind: SubsetSelectionKind::ManaSearch {
            rerollable_die_indices: vec![0, 1],
        },
        pool_size: 2,
        max_selections: 2,
        min_selections: 1,
        selected: vec![0],
    }));
    label_and_legal(&state, 1, LegalAction::SubsetSelect { index: 1 });
    let pending = state.players[0].pending.active.as_ref().unwrap();
    assert_eq!(
        option_action_identity(pending, &state.players[0], 0),
        Some(LegalAction::SubsetSelect { index: 0 })
    );
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::SubsetSelect { index: 0 }));
}

#[test]
fn tactic_transport_payload_is_not_an_action_option() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::LongNight { draw_limit: 3 },
    ));
    let pending = state.players[0].pending.active.as_ref().unwrap();
    let description = describe_pending(pending, &state.players[0], &state);
    assert!(description.options.is_empty());
    assert_eq!(description.transport_payload, ["3"]);
    assert_eq!(option_action_identity(pending, &state.players[0], 0), None);
}

#[test]
fn card_offer_choices_map_to_the_matching_selection_action() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    let mut offered = arrayvec::ArrayVec::new();
    offered.push(CardId::from(CARD_MARCH));
    state.players[0].pending.active = Some(ActivePending::Training(PendingTraining {
        source_card_id: CardId::from(CARD_TRAINING),
        mode: EffectMode::Basic,
        phase: BookOfWisdomPhase::SelectFromOffer,
        thrown_card_color: None,
        available_offer_cards: offered.clone(),
    }));
    label_and_legal(
        &state,
        0,
        LegalAction::ResolveTraining { selection_index: 0 },
    );
    state.players[0].pending.active = Some(ActivePending::BookOfWisdom(PendingBookOfWisdom {
        source_card_id: CardId::from(CARD_BOOK_OF_WISDOM),
        mode: EffectMode::Basic,
        phase: BookOfWisdomPhase::SelectFromOffer,
        thrown_card_color: None,
        available_offer_cards: offered,
    }));
    label_and_legal(
        &state,
        0,
        LegalAction::ResolveBookOfWisdom { selection_index: 0 },
    );
}

#[test]
fn resolve_choice_identity_preserves_filtered_original_index() {
    use mk_types::{
        effect::CardEffect,
        pending::{ChoiceResolution, PendingChoice},
        state::PlayerFlags,
    };
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainInfluence { amount: 3 },
        ],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    label_and_legal(&state, 1, LegalAction::ResolveChoice { choice_index: 1 });
    let pending = state.players[0].pending.active.as_ref().unwrap();
    assert_eq!(
        option_action_identity(pending, &state.players[0], 0),
        Some(LegalAction::ResolveChoice { choice_index: 0 })
    );
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
}

#[test]
fn tome_of_all_spells_options_preserve_sparse_hand_indexes_and_spell_order() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.spells = vec![
        CardId::from(CARD_MANA_MELTDOWN),
        CardId::from(CARD_RESTORATION),
    ];
    state.players[0].hand = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_MARCH),
    ];
    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(
        PendingTomeOfAllSpells {
            source_card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mode: EffectMode::Basic,
            phase: TomeOfAllSpellsPhase::SelectCard,
            discarded_color: None,
            available_spells: Vec::new(),
        },
    ));

    let legal = enumerate_legal_actions(&state, 0).actions;
    for filtered_index in [0, 1, 2] {
        assert!(!legal.contains(&LegalAction::ResolveTomeOfAllSpells {
            selection_index: filtered_index,
        }));
    }
    label_and_legal(
        &state,
        3,
        LegalAction::ResolveTomeOfAllSpells { selection_index: 3 },
    );
    label_and_legal(
        &state,
        4,
        LegalAction::ResolveTomeOfAllSpells { selection_index: 4 },
    );
    let pending = state.players[0].pending.active.as_ref().unwrap();
    let desc = describe_pending(pending, &state.players[0], &state);
    assert_eq!(desc.options[3].label, "Discard Rage");
    assert_eq!(desc.options[4].label, "Discard March");
    assert_eq!(option_action_identity(pending, &state.players[0], 5), None);

    state.combat = Some(Box::new(mk_types::state::CombatState {
        phase: mk_types::enums::CombatPhase::Attack,
        ..mk_types::state::CombatState::default()
    }));
    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(
        PendingTomeOfAllSpells {
            source_card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mode: EffectMode::Powered,
            phase: TomeOfAllSpellsPhase::SelectSpell,
            discarded_color: None,
            available_spells: vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_FLAME_WALL)],
        },
    ));
    label_and_legal(
        &state,
        0,
        LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
    );
    label_and_legal(
        &state,
        1,
        LegalAction::ResolveTomeOfAllSpells { selection_index: 1 },
    );
    let pending = state.players[0].pending.active.as_ref().unwrap();
    let desc = describe_pending(pending, &state.players[0], &state);
    assert_eq!(desc.options[0].label, "Cast Fireball");
    assert_eq!(desc.options[1].label, "Cast Flame Wall");
    assert_eq!(option_action_identity(pending, &state.players[0], 2), None);
}

#[test]
fn circlet_of_proficiency_options_map_one_to_one_to_available_skills() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    let skills = vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS), SkillId::from(SKILL_ARYTHEA_DARK_NEGOTIATION)];

    state.players[0].pending.active = Some(ActivePending::CircletOfProficiency(
        PendingCircletOfProficiency {
            mode: EffectMode::Basic,
            available_skills: skills.clone(),
        },
    ));
    label_and_legal(
        &state,
        0,
        LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
    );
    label_and_legal(
        &state,
        1,
        LegalAction::ResolveCircletOfProficiency { selection_index: 1 },
    );
    let pending = state.players[0].pending.active.as_ref().unwrap();
    let desc = describe_pending(pending, &state.players[0], &state);
    assert_eq!(desc.options[0].label, "Use Arythea Dark Paths");
    assert_eq!(desc.options[1].label, "Use Arythea Dark Negotiation");
    assert_eq!(option_action_identity(pending, &state.players[0], 2), None);

    state.players[0].pending.active = Some(ActivePending::CircletOfProficiency(
        PendingCircletOfProficiency {
            mode: EffectMode::Powered,
            available_skills: skills,
        },
    ));
    label_and_legal(
        &state,
        0,
        LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
    );
    label_and_legal(
        &state,
        1,
        LegalAction::ResolveCircletOfProficiency { selection_index: 1 },
    );
    let pending = state.players[0].pending.active.as_ref().unwrap();
    let desc = describe_pending(pending, &state.players[0], &state);
    assert_eq!(desc.options[0].label, "Gain Arythea Dark Paths");
    assert_eq!(desc.options[1].label, "Gain Arythea Dark Negotiation");
    assert_eq!(option_action_identity(pending, &state.players[0], 2), None);
}
