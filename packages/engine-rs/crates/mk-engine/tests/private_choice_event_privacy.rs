//! Choices involving a private hand must not expose card IDs in broadcast events.
use mk_engine::{
    action_pipeline::{apply_checked_action, apply_legal_action, ApplyResult},
    client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_multiplayer_game, create_two_player_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, ManaColor, RoundPhase},
    events::GameEvent,
    ids::{CardId, SkillId},
    legal_action::{HigherLevelDraftAction, LegalAction},
    modifier::{ModifierEffect, ShapeshiftTarget},
    pending::{ActivePending, ChoiceResolution, InvocationOption, PendingChoice},
    state::GameState,
};
use mk_data::{
    cards::{CARD_DETERMINATION, CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_WOUND},
    scenarios::{apply_higher_level_variant, full_conquest_2p, SCENARIO_FULL_CONQUEST_2P},
    skills::SKILL_BRAEVALAR_SHAPESHIFT,
    tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START},
};

const PRIVATE_CARD: &str = CARD_STAMINA;

fn state_with_choice(resolution: ChoiceResolution, count: usize) -> GameState {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(PRIVATE_CARD)];
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; count],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution,
    }));
    state
}

fn resolve_private_choice(mut state: GameState, index: usize, expected: &str) -> GameState {
    let owner = to_client_state(&state, &state.players[0].id);
    let label = &owner.players[0].pending.as_ref().unwrap().options[index];
    assert!(label.contains(PRIVATE_CARD), "owner label: {label}");
    let opponent = to_client_state(&state, &state.players[1].id);
    assert!(opponent.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice {
        choice_index: index,
    };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let public_description = result
        .events
        .iter()
        .find_map(|event| match event {
            GameEvent::ChoiceResolved {
                chosen_description, ..
            } => chosen_description.as_deref(),
            _ => None,
        })
        .expect("choice event with description");
    assert_eq!(public_description, expected);
    assert!(!public_description.contains(PRIVATE_CARD));
    state
}

#[test]
fn invocation_discard_keeps_card_identity_private() {
    let state = state_with_choice(
        ChoiceResolution::InvocationDiscard {
            options: vec![InvocationOption {
                card_id: CardId::from(PRIVATE_CARD),
                is_wound: false,
                mana_color: ManaColor::Green,
            }],
        },
        1,
    );
    let resolved = resolve_private_choice(state, 0, "Discard a card for Green mana");
    assert_eq!(
        resolved.players[0].discard,
        vec![CardId::from(PRIVATE_CARD)]
    );
    assert!(resolved.players[0]
        .pure_mana
        .iter()
        .any(|mana| mana.color == ManaColor::Green));
}

#[test]
fn boost_choice_event_does_not_include_hand_card_name() {
    let state = state_with_choice(
        ChoiceResolution::BoostTarget {
            eligible_hand_indices: vec![0],
        },
        1,
    );
    let resolved = resolve_private_choice(state, 0, "Boost a card");
    assert!(resolved.players[0]
        .play_area
        .contains(&CardId::from(PRIVATE_CARD)));
}

#[test]
fn discard_for_crystal_keeps_card_identity_private() {
    let state = state_with_choice(
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids: vec![CardId::from(PRIVATE_CARD)],
            optional: true,
            consume_savage_harvesting: false,
        },
        2,
    );
    let resolved = resolve_private_choice(state, 1, "Discard a card for a crystal");
    assert_eq!(
        resolved.players[0].discard,
        vec![CardId::from(PRIVATE_CARD)]
    );
    assert!(resolved.players[0].hand.is_empty());
}

#[test]
fn shapeshift_selection_keeps_card_identity_private() {
    use mk_types::pending::ShapeshiftCardOption;
    let state = state_with_choice(
        ChoiceResolution::ShapeshiftCardSelect {
            options: vec![ShapeshiftCardOption {
                hand_index: 0,
                card_id: CardId::from(PRIVATE_CARD),
            }],
        },
        1,
    );
    let resolved = resolve_private_choice(state, 0, "Select a card to transform");
    assert_eq!(resolved.players[0].hand, vec![CardId::from(PRIVATE_CARD)]);
    assert!(matches!(
        resolved.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::ShapeshiftTypeSelect { .. },
            ..
        }))
    ));
}

#[test]
fn discard_for_crystal_optional_skip_does_not_discard() {
    let mut state = state_with_choice(
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids: vec![CardId::from(PRIVATE_CARD)],
            optional: true,
            consume_savage_harvesting: false,
        },
        2,
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    assert!(result.events.iter().any(|event| matches!(event,
        GameEvent::ChoiceResolved { chosen_description: Some(description), .. } if description == "Skip")));
    assert_eq!(state.players[0].hand, vec![CardId::from(PRIVATE_CARD)]);
    assert!(state.players[0].discard.is_empty());
}

#[test]
fn invocation_wound_choice_keeps_card_identity_private_and_discards_wound() {
    let mut state = state_with_choice(
        ChoiceResolution::InvocationDiscard {
            options: vec![InvocationOption {
                card_id: CardId::from(CARD_WOUND),
                is_wound: true,
                mana_color: ManaColor::Black,
            }],
        },
        1,
    );
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    let owner = to_client_state(&state, &state.players[0].id);
    assert_eq!(
        owner.players[0].pending.as_ref().unwrap().options[0],
        "Discard wound for Black mana"
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    assert!(result.events.iter().any(|event| matches!(event,
        GameEvent::ChoiceResolved { chosen_description: Some(description), .. } if description == "Discard a card for Black mana")));
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_WOUND)]);
    assert_eq!(state.wound_pile_count, None);
    assert!(state.players[0]
        .pure_mana
        .iter()
        .any(|mana| mana.color == ManaColor::Black));
}

fn exec_checked(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> ApplyResult {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(action),
        "expected {action:?} in legal actions"
    );
    apply_checked_action(state, undo, player_idx, action, legal.epoch)
        .expect("checked legal action should succeed")
}

fn choice_resolved_description(result: &ApplyResult) -> Option<&str> {
    result.events.iter().find_map(|event| match event {
        GameEvent::ChoiceResolved {
            chosen_description, ..
        } => chosen_description.as_deref(),
        _ => None,
    })
}

fn has_shapeshift_modifier(
    state: &GameState,
    card_id: &str,
    expected_target: ShapeshiftTarget,
) -> bool {
    state.active_modifiers.iter().any(|modifier| {
        matches!(
            &modifier.effect,
            ModifierEffect::ShapeshiftActive {
                target_card_id,
                target_type,
                ..
            } if target_card_id.as_str() == card_id && *target_type == expected_target
        )
    })
}

#[test]
fn shapeshift_type_select_broadcast_event_hides_unplayed_hand_card_from_setup() {
    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 2, None).expect("higher-level variant level 2");

    let mut found = None;
    for seed in 1u32..=400 {
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Braevalar, Hero::Tovak],
            cfg.clone(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();

        let shapeshift_idx = match &state.players[0].pending.active {
            Some(ActivePending::LevelUpReward(reward)) => reward
                .drawn_skills
                .iter()
                .position(|s| s.as_str() == SKILL_BRAEVALAR_SHAPESHIFT),
            _ => None,
        };
        let Some(skill_index) = shapeshift_idx else {
            continue;
        };

        exec_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChooseLevelUpSkill {
                skill_index,
                from_common_pool: false,
            },
        );
        exec_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );
        exec_checked(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: false,
            },
        );
        exec_checked(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );

        while state.round_phase == RoundPhase::TacticsSelection {
            let chooser_idx = state
                .players
                .iter()
                .position(|p| Some(&p.id) == state.current_tactic_selector.as_ref())
                .expect("tactic chooser exists");
            let tactic_id = if chooser_idx == 0 {
                TACTIC_EARLY_BIRD
            } else {
                TACTIC_GREAT_START
            };
            exec_checked(
                &mut state,
                &mut undo,
                chooser_idx,
                &LegalAction::SelectTactic {
                    tactic_id: tactic_id.into(),
                },
            );
        }

        let has_swiftness = state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_SWIFTNESS);
        let has_march = state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MARCH);
        if has_swiftness && has_march {
            found = Some((state, undo, seed));
            break;
        }
    }

    let (mut base_state, mut base_undo, seed) = found
        .expect("a seed in 1..=400 should give Braevalar Shapeshift with Swiftness and March");
    let owner_id = base_state.players[0].id.clone();
    let opp_id = base_state.players[1].id.clone();

    exec_checked(
        &mut base_state,
        &mut base_undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
        },
    );

    let option_idx = |target_card: &str| match &base_state.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::ShapeshiftCardSelect { options },
            ..
        })) => options
            .iter()
            .position(|o| o.card_id.as_str() == target_card)
            .expect("target card in ShapeshiftCardSelect"),
        other => panic!("expected ShapeshiftCardSelect, got {other:?}"),
    };

    let swiftness_idx = option_idx(CARD_SWIFTNESS);
    let march_idx = option_idx(CARD_MARCH);

    let mut branch_swift = base_state.clone();
    let mut undo_swift = base_undo.clone();
    let step1_swift = exec_checked(
        &mut branch_swift,
        &mut undo_swift,
        0,
        &LegalAction::ResolveChoice {
            choice_index: swiftness_idx,
        },
    );

    let mut branch_march = base_state.clone();
    let mut undo_march = base_undo.clone();
    let step1_march = exec_checked(
        &mut branch_march,
        &mut undo_march,
        0,
        &LegalAction::ResolveChoice {
            choice_index: march_idx,
        },
    );

    // Matched control: Step 1 ShapeshiftCardSelect stays redacted across both private cards.
    assert_eq!(
        choice_resolved_description(&step1_swift),
        Some("Select a card to transform")
    );
    assert_eq!(
        choice_resolved_description(&step1_march),
        Some("Select a card to transform")
    );

    // Owner UI preserves card-specific type labels while opponent UI hides options.
    assert_eq!(
        to_client_state(&branch_swift, &owner_id).players[0]
            .pending
            .as_ref()
            .unwrap()
            .options,
        ["2 Attack", "2 Block"]
    );
    assert_eq!(
        to_client_state(&branch_march, &owner_id).players[0]
            .pending
            .as_ref()
            .unwrap()
            .options,
        ["Attack", "Block"]
    );
    let opp_before_swift = to_client_state(&branch_swift, &opp_id);
    let opp_before_march = to_client_state(&branch_march, &opp_id);
    assert_eq!(
        opp_before_swift, opp_before_march,
        "seed {seed}: opponent view before Step 2 must match"
    );
    assert!(opp_before_swift.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());

    let action = LegalAction::ResolveChoice { choice_index: 0 };
    let res_swift = exec_checked(&mut branch_swift, &mut undo_swift, 0, &action);
    let res_march = exec_checked(&mut branch_march, &mut undo_march, 0, &action);

    assert!(branch_swift.players[0].play_area.is_empty());
    assert!(branch_march.players[0].play_area.is_empty());
    assert!(branch_swift.players[0].pending.active.is_none());
    assert!(branch_march.players[0].pending.active.is_none());
    assert!(has_shapeshift_modifier(
        &branch_swift,
        CARD_SWIFTNESS,
        ShapeshiftTarget::Attack
    ));
    assert!(has_shapeshift_modifier(
        &branch_march,
        CARD_MARCH,
        ShapeshiftTarget::Attack
    ));
    assert_eq!(
        to_client_state(&branch_swift, &opp_id),
        to_client_state(&branch_march, &opp_id),
        "seed {seed}: opponent view after Step 2 must match"
    );
    assert_eq!(
        res_swift.events, res_march.events,
        "seed {seed}: Step 2 ShapeshiftTypeSelect broadcast events must be card-invariant"
    );
    assert_eq!(
        res_swift.events,
        vec![GameEvent::ChoiceResolved {
            player_id: owner_id,
            choice_index: 0,
            card_id: None,
            skill_id: Some(SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT)),
            chosen_description: Some("Transform card type".to_string()),
        }]
    );
}

#[test]
fn shapeshift_type_select_redacts_across_cards_and_target_types() {
    let cases = [
        (
            CARD_SWIFTNESS,
            ["2 Attack", "2 Block"],
            [ShapeshiftTarget::Attack, ShapeshiftTarget::Block],
        ),
        (
            CARD_MARCH,
            ["Attack", "Block"],
            [ShapeshiftTarget::Attack, ShapeshiftTarget::Block],
        ),
        (
            CARD_STAMINA,
            ["Attack", "Block"],
            [ShapeshiftTarget::Attack, ShapeshiftTarget::Block],
        ),
        (
            CARD_DETERMINATION,
            ["Move", "5 Attack"],
            [ShapeshiftTarget::Move, ShapeshiftTarget::Attack],
        ),
        (
            CARD_RAGE,
            ["Move", "4 Block"],
            [ShapeshiftTarget::Move, ShapeshiftTarget::Block],
        ),
    ];

    let mut events_by_index: [Option<Vec<GameEvent>>; 2] = [None, None];
    let mut opp_before_ref = None;
    let mut opp_after_ref = None;

    for (card_id, expected_owner_options, expected_targets) in cases {
        let mut base = create_two_player_game(42, Hero::Braevalar, Hero::Tovak);
        base.round_phase = RoundPhase::PlayerTurns;
        base.players[0]
            .skills
            .push(SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT));
        base.players[0].hand = vec![CardId::from(card_id)];
        let owner_id = base.players[0].id.clone();
        let opp_id = base.players[1].id.clone();
        let mut base_undo = UndoStack::new();

        // Single eligible card skips Step 1 and enters ShapeshiftTypeSelect directly.
        exec_checked(
            &mut base,
            &mut base_undo,
            0,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
            },
        );
        assert!(matches!(
            base.players[0].pending.active,
            Some(ActivePending::Choice(PendingChoice {
                resolution: ChoiceResolution::ShapeshiftTypeSelect { .. },
                ..
            }))
        ));

        let owner_view = to_client_state(&base, &owner_id);
        assert_eq!(
            owner_view.players[0].pending.as_ref().unwrap().options,
            expected_owner_options,
            "owner UI options must remain intact for {card_id}"
        );

        let opp_before = to_client_state(&base, &opp_id);
        assert!(opp_before.players[0]
            .pending
            .as_ref()
            .unwrap()
            .options
            .is_empty());
        if let Some(ref expected) = opp_before_ref {
            assert_eq!(&opp_before, expected, "opponent view before Step 2 diverged on {card_id}");
        } else {
            opp_before_ref = Some(opp_before);
        }

        for (choice_index, expected_target) in expected_targets.into_iter().enumerate() {
            let mut state = base.clone();
            let mut undo = base_undo.clone();
            let result = exec_checked(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index },
            );

            assert!(state.players[0].play_area.is_empty());
            assert_eq!(state.players[0].hand, vec![CardId::from(card_id)]);
            assert!(state.players[0].pending.active.is_none());
            assert!(
                has_shapeshift_modifier(&state, card_id, expected_target),
                "expected ShapeshiftActive for {card_id} -> {expected_target:?}"
            );

            let opp_after = to_client_state(&state, &opp_id);
            if let Some(ref expected) = opp_after_ref {
                assert_eq!(
                    &opp_after, expected,
                    "opponent view after Step 2 diverged on {card_id} option {choice_index}"
                );
            } else {
                opp_after_ref = Some(opp_after);
            }

            assert_eq!(
                choice_resolved_description(&result),
                Some("Transform card type"),
                "description leaked card/target for {card_id} option {choice_index}"
            );

            if let Some(ref expected_events) = events_by_index[choice_index] {
                assert_eq!(
                    &result.events, expected_events,
                    "broadcast events diverged across cards for choice_index {choice_index} ({card_id})"
                );
            } else {
                events_by_index[choice_index] = Some(result.events);
            }
        }
    }
}
