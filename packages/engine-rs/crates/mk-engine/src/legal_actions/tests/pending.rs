use super::*;
use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS};
use mk_data::enemies::{ENEMY_PROWLERS, ENEMY_ZOMBIE_HORDE};
use mk_data::units::{UNIT_FORESTERS, UNIT_PEASANTS};

// =========================================================================
// Pending choice
// =========================================================================

#[test]
fn pending_choice_emits_resolve_choices() {
    use mk_types::effect::CardEffect;
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            },
        ],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));

    let legal = enumerate_legal_actions(&state, 0);
    let choices: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .collect();
    assert_eq!(choices.len(), 2, "should have 2 choice options");
}

#[test]
fn pending_meditation_select_cards_enumeration() {
    let mut state = setup_game(vec![CARD_MARCH]);
    // Put 3 cards in discard so Trance requires manual selection (<= 2 auto-selects).
    state.players[0].discard.push(mk_types::ids::CardId::from(CARD_RAGE));
    state.players[0].discard.push(mk_types::ids::CardId::from(CARD_STAMINA));
    state.players[0].discard.push(mk_types::ids::CardId::from(CARD_SWIFTNESS));
    state.players[0].pending.active = Some(ActivePending::Meditation(
        mk_types::pending::PendingMeditation {
            version: mk_types::pending::EffectMode::Powered,
            phase: mk_types::pending::MeditationPhase::SelectCards,
            selected_card_ids: vec![],
            selected_discard_indices: vec![],
        },
    ));
    let legal = enumerate_legal_actions(&state, 0);
    let med_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveMeditation { .. }))
        .collect();
    // Should have 3 meditation card selections (rage + stamina + swiftness)
    assert_eq!(med_actions.len(), 3, "Should enumerate 3 discard cards for meditation");
    // No MeditationDoneSelecting
    assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::MeditationDoneSelecting)));
}

// =========================================================================
// Level-up reward tests
// =========================================================================

#[test]
fn level_up_at_level_2_queues_reward() {
    let mut state = setup_level_up_game(3); // 3 fame = level 2

    // Verify player has remaining hero skills
    assert_eq!(state.players[0].remaining_hero_skills.len(), 10);

    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    // Level should be updated to 2
    assert_eq!(state.players[0].level, 2);
    // Should have an active LevelUpReward pending
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::LevelUpReward(_))
        ),
        "Should have LevelUpReward pending after reaching level 2"
    );
    // 2 skills drawn from remaining, so 8 left
    assert_eq!(state.players[0].remaining_hero_skills.len(), 8);
    // Verify drawn skills has 2 entries
    if let Some(ActivePending::LevelUpReward(ref reward)) = state.players[0].pending.active {
        assert_eq!(reward.drawn_skills.len(), 2);
        assert_eq!(reward.level, 2);
    }
}

#[test]
fn level_up_reward_enumerates_skill_options() {
    let mut state = setup_level_up_game(3); // level 2
    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    let legal = enumerate_legal_actions(&state, 0);
    // Step 1: 2 drawn skills (no common pool yet)
    let skill_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ChooseLevelUpSkill { .. }))
        .collect();
    assert_eq!(skill_actions.len(), 2, "Should enumerate 2 drawn skill options");
}

#[test]
fn level_up_common_pool_enumerates_skills() {
    let mut state = setup_level_up_game(3);
    // Pre-populate common pool with 2 skills
    state
        .offers
        .common_skills
        .push(mk_types::ids::SkillId::from("common_a"));
    state
        .offers
        .common_skills
        .push(mk_types::ids::SkillId::from("common_b"));

    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    let legal = enumerate_legal_actions(&state, 0);
    let common_pool_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ChooseLevelUpSkill { from_common_pool: true, .. }))
        .collect();

    // 2 common skills
    assert_eq!(common_pool_actions.len(), 2);
}

#[test]
fn choose_skill_from_drawn_pair() {
    let mut state = setup_level_up_game(3);
    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    // Get the drawn skills for comparison
    let reward = match &state.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) => r.clone(),
        _ => panic!("Expected LevelUpReward pending"),
    };
    let skill_0 = reward.drawn_skills[0].clone();
    let skill_1 = reward.drawn_skills[1].clone();

    // Step 1: Choose skill_0 from drawn pair
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions(&state, 0);
    let action = LegalAction::ChooseLevelUpSkill {
        skill_index: 0,
        from_common_pool: false,
    };
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    // Chosen skill should be in player's skills
    assert!(
        state.players[0].skills.contains(&skill_0),
        "Chosen skill should be added to player.skills"
    );
    // Other skill should be in common pool
    assert!(
        state.offers.common_skills.contains(&skill_1),
        "Unchosen skill should go to common pool"
    );
    // Should now be in SelectAdvancedAction phase
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::LevelUpReward(ref r))
                if r.phase == mk_types::pending::LevelUpRewardPhase::SelectAdvancedAction
        ),
        "Should be in SelectAdvancedAction phase"
    );
}

#[test]
fn choose_skill_from_common_pool() {
    let mut state = setup_level_up_game(3);
    // Pre-populate common pool with a skill
    let common_skill = mk_types::ids::SkillId::from("test_common_skill");
    state.offers.common_skills.push(common_skill.clone());

    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    let reward = match &state.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) => r.clone(),
        _ => panic!("Expected LevelUpReward pending"),
    };
    let drawn_0 = reward.drawn_skills[0].clone();
    let drawn_1 = reward.drawn_skills[1].clone();
    // Common pool pick is forced to take lowest-position AA per rules.
    let lowest_aa_id = state.offers.advanced_actions.last().unwrap().clone();

    // Choose from common pool (index 0 = test_common_skill) — AA auto-resolved
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions(&state, 0);
    let action = LegalAction::ChooseLevelUpSkill {
        skill_index: 0,
        from_common_pool: true,
    };
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    // Common skill should be in player's skills
    assert!(
        state.players[0].skills.contains(&common_skill),
        "Common pool skill should be added to player.skills"
    );
    // Both drawn skills should be in common pool
    assert!(
        state.offers.common_skills.contains(&drawn_0),
        "Drawn skill 0 should go to common pool when picking from common"
    );
    assert!(
        state.offers.common_skills.contains(&drawn_1),
        "Drawn skill 1 should go to common pool when picking from common"
    );
    // Auto-resolved AA should be removed from the offer
    assert!(
        !state.offers.advanced_actions.contains(&lowest_aa_id),
        "Auto-resolved AA should be removed from the offer"
    );
    // Auto-resolved AA should be in player's hand or deck (placed on top of deed deck)
    assert!(
        state.players[0].hand.contains(&lowest_aa_id) || state.players[0].deck.contains(&lowest_aa_id),
        "Auto-resolved AA should be in player's hand or deck"
    );
}

#[test]
fn aa_placed_on_deck_top() {
    let mut state = setup_level_up_game(3);
    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    let aa_id = state.offers.advanced_actions[0].clone();
    let old_offer_len = state.offers.advanced_actions.len();
    let old_deck_top = state.decks.advanced_action_deck[0].clone();

    let mut undo = UndoStack::new();
    // Step 1: pick skill
    let legal = enumerate_legal_actions(&state, 0);
    let action = LegalAction::ChooseLevelUpSkill {
        skill_index: 0,
        from_common_pool: false,
    };
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    // Step 2: pick AA
    let legal2 = enumerate_legal_actions(&state, 0);
    let action2 = LegalAction::ChooseLevelUpAdvancedAction {
        advanced_action_id: aa_id.clone(),
    };
    apply_legal_action(&mut state, &mut undo, 0, &action2, legal2.epoch).unwrap();

    // AA should be at front of deck (card draw hasn't happened yet from deck perspective)
    // But after card_flow runs, cards are drawn from deck.
    // The AA was inserted at position 0 of deck before card_flow, so it should be in hand now.
    let in_hand = state.players[0].hand.contains(&aa_id);
    let in_deck = state.players[0].deck.contains(&aa_id);
    assert!(
        in_hand || in_deck,
        "Chosen AA should be in hand (drawn) or deck: aa={}, hand={:?}, deck_front={:?}",
        aa_id,
        state.players[0].hand,
        state.players[0].deck.first()
    );

    // Offer should be replenished (same size or one less if deck was empty)
    assert!(
        state.offers.advanced_actions.len() >= old_offer_len - 1,
        "AA offer should be replenished"
    );
    // The old deck top should now be in the offer (replenished)
    assert!(
        state.offers.advanced_actions.contains(&old_deck_top)
            || state.players[0].hand.contains(&old_deck_top)
            || state.players[0].deck.contains(&old_deck_top),
        "Old deck top should have moved somewhere"
    );
}

#[test]
fn card_draw_after_last_reward() {
    let mut state = setup_level_up_game(3); // level 2 only
    state.players[0].deck = (0..10)
        .map(|i| CardId::from(format!("card_{}", i)))
        .collect();

    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    // Hand should be empty (was reset, card draw deferred)
    // Actually the turn was reset, play_area moved to discard
    // Hand is empty because reset_player_turn doesn't touch hand,
    // but process_card_flow was skipped.
    let hand_before = state.players[0].hand.len();

    // Resolve the level-up reward (two steps)
    let aa_id = state.offers.advanced_actions[0].clone();
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions(&state, 0);
    let action = LegalAction::ChooseLevelUpSkill {
        skill_index: 0,
        from_common_pool: false,
    };
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let legal2 = enumerate_legal_actions(&state, 0);
    let action2 = LegalAction::ChooseLevelUpAdvancedAction {
        advanced_action_id: aa_id,
    };
    apply_legal_action(&mut state, &mut undo, 0, &action2, legal2.epoch).unwrap();

    // After resolving the last reward, card_flow should have run.
    // Hand should now be drawn up to hand_limit (5 at level 2).
    assert!(
        state.players[0].hand.len() > hand_before,
        "Card draw should happen after last reward resolved (hand: {} > {})",
        state.players[0].hand.len(),
        hand_before
    );
    assert_eq!(
        state.players[0].hand.len(),
        state.players[0].hand_limit as usize,
        "Hand should be drawn up to hand limit"
    );
}

#[test]
fn card_draw_deferred_during_rewards() {
    let mut state = setup_level_up_game(3);
    state.players[0].deck = (0..10)
        .map(|i| CardId::from(format!("card_{}", i)))
        .collect();

    // Before end_turn: note play_area and hand state
    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    // After play: hand=0, play_area=1 (march), deck=10

    let result = crate::end_turn::end_turn(&mut state, 0).unwrap();
    assert!(
        matches!(result, crate::end_turn::EndTurnResult::AwaitingLevelUpRewards),
        "Should return AwaitingLevelUpRewards, got {:?}",
        result
    );

    // Card flow should NOT have run — hand should still be small
    // play_area was moved to discard by end_turn before card_flow was skipped
    // But actually reset_player_turn doesn't move play_area to discard — process_card_flow does.
    // Hmm, let me check: process_card_flow moves play_area → discard AND draws cards.
    // Since we skipped process_card_flow, play_area should still have march.
    // Actually no — looking at the code, process_card_flow is what moves play_area → discard.
    // Since we skip it, play_area is untouched. But the hand was 0 after play_card.
    // So hand should be 0 still.
    assert_eq!(
        state.players[0].hand.len(),
        0,
        "Card draw should be deferred while rewards are pending"
    );
}

#[test]
fn multiple_level_ups_chain_rewards() {
    // Get enough fame for levels 2 AND 4 simultaneously (fame 14 = level 4)
    let mut state = setup_level_up_game(14);
    state.players[0].deck = (0..10)
        .map(|i| CardId::from(format!("card_{}", i)))
        .collect();

    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    // Level should jump to 4
    assert_eq!(state.players[0].level, 4);
    // 4 skills drawn (2 for level 2 + 2 for level 4)
    assert_eq!(state.players[0].remaining_hero_skills.len(), 6);

    // First reward should be active (level 2)
    let first_reward = match &state.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) => r.clone(),
        _ => panic!("Expected LevelUpReward pending"),
    };
    assert_eq!(first_reward.level, 2);

    // Resolve first reward (two steps)
    let aa_id = state.offers.advanced_actions[0].clone();
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions(&state, 0);
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ChooseLevelUpSkill { skill_index: 0, from_common_pool: false },
        legal.epoch,
    ).unwrap();
    let legal_aa = enumerate_legal_actions(&state, 0);
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id: aa_id },
        legal_aa.epoch,
    ).unwrap();

    // Second reward should now be active (level 4)
    let second_reward = match &state.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) => r.clone(),
        _ => panic!("Expected second LevelUpReward pending"),
    };
    assert_eq!(second_reward.level, 4);

    // Resolve second reward (two steps)
    let aa_id2 = state.offers.advanced_actions[0].clone();
    let legal2 = enumerate_legal_actions(&state, 0);
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ChooseLevelUpSkill { skill_index: 0, from_common_pool: false },
        legal2.epoch,
    ).unwrap();
    let legal2_aa = enumerate_legal_actions(&state, 0);
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id: aa_id2 },
        legal2_aa.epoch,
    ).unwrap();

    // No more pending — card draw should have happened
    assert!(
        state.players[0].pending.active.is_none(),
        "No more pending after all rewards resolved"
    );
    assert_eq!(
        state.players[0].skills.len(),
        2,
        "Should have 2 skills from 2 level-up rewards"
    );
    // Hand should be drawn up to hand limit
    assert!(
        !state.players[0].hand.is_empty(),
        "Hand should have cards after card draw"
    );
}

#[test]
fn player_starts_with_10_remaining_skills() {
    let state = create_solo_game(42, Hero::Arythea);
    assert_eq!(
        state.players[0].remaining_hero_skills.len(),
        10,
        "Player should start with 10 hero skills in remaining pool"
    );
}

#[test]
fn no_level_up_reward_at_odd_levels() {
    // Fame 8 = level 3 (odd level — stat upgrade only, no skill choice)
    let mut state = setup_level_up_game(8);
    state.players[0].level = 2; // Already at level 2, crossing to 3

    crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    assert_eq!(state.players[0].level, 3);
    // No pending — odd level doesn't trigger skill choice
    assert!(
        !matches!(
            state.players[0].pending.active,
            Some(ActivePending::LevelUpReward(_))
        ),
        "Odd level (3) should not queue a LevelUpReward"
    );
}

/// Regression: enumerate_site_reward_choice used current_player_index
/// (turn-order index) instead of player_idx. In solo mode with a dummy
/// player, current_player_index can be 1 while state.players has only
/// 1 entry, causing an index-out-of-bounds panic.
#[test]
fn site_reward_unit_with_dummy_player_does_not_panic() {
    use mk_types::pending::SiteReward;

    let mut state = setup_game(vec![CARD_MARCH]);
    // Simulate solo mode: dummy is turn_order[0], human is turn_order[1]
    state.turn_order = vec![
        PlayerId::from("__dummy__"),
        PlayerId::from("player_0"),
    ];
    state.current_player_index = 1;
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),
        UnitId::from(UNIT_FORESTERS),
    ];
    state.players[0].command_tokens = 2;
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    let undo = UndoStack::new();
    // player_idx=0 is the real index into state.players
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    // Should produce SelectReward for each unit in the offer
    let rewards: Vec<_> = legal.actions.iter()
        .filter(|a| matches!(a, LegalAction::SelectReward { .. }))
        .collect();
    assert_eq!(rewards.len(), 2, "Expected 2 unit reward choices, got {rewards:?}");
}

// =========================================================================
// Shared pending option pruning & fallback
// =========================================================================

fn set_pending_choice(state: &mut GameState, options: Vec<mk_types::effect::CardEffect>) {
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
}

fn resolve_choice_indices(state: &GameState) -> Vec<usize> {
    enumerate_legal_actions(state, 0)
        .actions
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(choice_index),
            _ => None,
        })
        .collect()
}

#[test]
fn pending_choice_prunes_by_interaction_and_combat_phase_and_preserves_fallback() {
    use mk_types::effect::CardEffect;
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    const MOD_COLDFIRE: &str = "mod_coldfire";

    // Normal turn: not interacting prunes influence-only; interacting prunes move-only.
    let mut state = setup_game(vec![CARD_MARCH]);
    set_pending_choice(
        &mut state,
        vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainInfluence { amount: 2 },
        ],
    );
    assert_eq!(resolve_choice_indices(&state), vec![0]);

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    assert_eq!(resolve_choice_indices(&state), vec![1]);

    // Normal fallback: if every option is filtered, emit all options so the player cannot deadlock.
    state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);
    set_pending_choice(
        &mut state,
        vec![
            CardEffect::GainInfluence { amount: 2 },
            CardEffect::GainInfluence { amount: 4 },
        ],
    );
    assert_eq!(resolve_choice_indices(&state), vec![0, 1]);

    // RangedSiege: only ranged attack survives without conversion; melee joins with TransformAttacksColdFire.
    let (mut rs_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    rs_state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    set_pending_choice(
        &mut rs_state,
        vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainBlock {
                amount: 2,
                element: Element::Physical,
            },
            CardEffect::GainAttack {
                amount: 2,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            },
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            },
        ],
    );
    assert_eq!(resolve_choice_indices(&rs_state), vec![2]);

    let pid = rs_state.players[0].id.clone();
    rs_state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_COLDFIRE),
        source: ModifierSource::Card {
            card_id: CardId::from(MOD_COLDFIRE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::TransformAttacksColdFire,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    assert_eq!(resolve_choice_indices(&rs_state), vec![2, 3]);

    // Block without Cumbersome keeps only Block; with Cumbersome keeps Move + Block.
    let (mut block_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    block_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let block_options = vec![
        CardEffect::GainMove { amount: 2 },
        CardEffect::GainBlock {
            amount: 2,
            element: Element::Physical,
        },
        CardEffect::GainAttack {
            amount: 3,
            combat_type: CombatType::Melee,
            element: Element::Physical,
        },
    ];
    set_pending_choice(&mut block_state, block_options.clone());
    assert_eq!(resolve_choice_indices(&block_state), vec![1]);

    let (mut cumb_block_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_ZOMBIE_HORDE]);
    cumb_block_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    set_pending_choice(&mut cumb_block_state, block_options);
    assert_eq!(resolve_choice_indices(&cumb_block_state), vec![0, 1]);

    // Attack prunes Move, Block, and WingsOfNight; fallback restores all when every option is pruned.
    let (mut attack_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    attack_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mixed_attack_options = vec![
        CardEffect::GainMove { amount: 2 },
        CardEffect::GainBlock {
            amount: 2,
            element: Element::Physical,
        },
        CardEffect::WingsOfNight,
        CardEffect::GainAttack {
            amount: 3,
            combat_type: CombatType::Melee,
            element: Element::Physical,
        },
    ];
    set_pending_choice(&mut attack_state, mixed_attack_options.clone());
    assert_eq!(resolve_choice_indices(&attack_state), vec![3]);

    set_pending_choice(
        &mut attack_state,
        vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainBlock {
                amount: 2,
                element: Element::Physical,
            },
            CardEffect::WingsOfNight,
        ],
    );
    assert_eq!(resolve_choice_indices(&attack_state), vec![0, 1, 2]);

    // AssignDamage does not prune options: use mixed options so it is distinguishable from Attack fallback.
    set_pending_choice(&mut attack_state, mixed_attack_options);
    attack_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    assert_eq!(resolve_choice_indices(&attack_state), vec![0, 1, 2, 3]);
}

#[test]
fn pending_discard_for_bonus_prunes_combat_phase_and_preserves_fallback() {
    use mk_types::effect::CardEffect;
    use mk_types::pending::PendingDiscardForBonus;


    let (mut state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    // Clear deck so DrawCards (index 4) is combat-useful yet unresolvable — exercising
    // both the first-pass and fallback is_resolvable guards independently of domination.
    state.players[0].deck.clear();
    state.players[0].pending.active = Some(ActivePending::DiscardForBonus(
        PendingDiscardForBonus {
            source_card_id: CardId::from(CARD_MARCH),
            choice_options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
                // Index 4: combat-useful in all phases, but unresolvable with an empty deck.
                CardEffect::DrawCards { count: 1 },
            ],
            bonus_per_card: 1,
            max_discards: 1,
            discard_filter: DiscardForBonusFilter::AnyMaxOneWound,
        },
    ));

    let collect_dfb = |s: &GameState| -> Vec<(usize, usize)> {
        enumerate_legal_actions(s, 0)
            .actions
            .into_iter()
            .filter_map(|a| match a {
                LegalAction::ResolveDiscardForBonus {
                    choice_index,
                    discard_count,
                } => Some((choice_index, discard_count)),
                _ => None,
            })
            .collect()
    };

    // Block phase keeps only Block (index 3) with discard_count 0..=1.
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    assert_eq!(collect_dfb(&state), vec![(3, 0), (3, 1)]);

    // Attack phase keeps only Attack (index 2) with discard_count 0..=1.
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert_eq!(collect_dfb(&state), vec![(2, 0), (2, 1)]);

    // RangedSiege prunes all four options -> fallback emits all resolvable options × 0..=1.
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    assert_eq!(
        collect_dfb(&state),
        vec![
            (0, 0),
            (0, 1),
            (1, 0),
            (1, 1),
            (2, 0),
            (2, 1),
            (3, 0),
            (3, 1),
        ]
    );
}

#[test]
fn level_up_common_pool_excludes_own_hero_rejected_skill() {
    use crate::action_pipeline::ApplyError;
    use mk_data::scenarios::{
        apply_higher_level_variant, full_conquest_2p, SCENARIO_FULL_CONQUEST_2P,
    };
    use mk_data::skills::{SKILL_TOVAK_DOUBLE_TIME, SKILL_TOVAK_MOTIVATION};
    use mk_types::legal_action::HigherLevelDraftAction;
    use mk_types::pending::LevelUpRewardPhase;

    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 5, None).unwrap();
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    crate::setup::place_initial_tiles(&mut state);

    let level_2_drawn = match &state.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) => {
            assert_eq!(r.level, 2);
            assert_eq!(r.phase, LevelUpRewardPhase::SelectSkill);
            r.drawn_skills.clone()
        }
        other => panic!("expected level 2 LevelUpReward, got {other:?}"),
    };
    let motivation_idx = level_2_drawn
        .iter()
        .position(|s| s.as_str() == SKILL_TOVAK_MOTIVATION)
        .unwrap_or_else(|| {
            panic!("expected Tovak Motivation in seed 42 draw, got {level_2_drawn:?}")
        });
    let rejected_skill = level_2_drawn[1 - motivation_idx].clone();
    assert_eq!(rejected_skill.as_str(), SKILL_TOVAK_DOUBLE_TIME);

    let mut undo = UndoStack::new();
    let legal_l2 = enumerate_legal_actions(&state, 0);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: motivation_idx,
            from_common_pool: false,
        },
        legal_l2.epoch,
    )
    .unwrap();

    assert_eq!(state.offers.common_skills, vec![rejected_skill.clone()]);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(ref r))
            if r.level == 4 && r.phase == LevelUpRewardPhase::SelectSkill
    ));

    // At level 4, Tovak must neither see nor be able to directly apply index 0.
    let legal_l4 = enumerate_legal_actions(&state, 0);
    let reclaim_action = LegalAction::ChooseLevelUpSkill {
        skill_index: 0,
        from_common_pool: true,
    };
    assert!(
        !legal_l4.actions.contains(&reclaim_action),
        "Tovak must not be offered own rejected skill from common_skills at level 4"
    );
    assert!(
        !legal_l4
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ChooseLevelUpSkill { from_common_pool: true, .. })),
        "Tovak must have no selectable common-pool skills when only own skill is present"
    );

    let mut reject_undo = UndoStack::new();
    reject_undo.save(&state);
    let epoch_before = state.action_epoch;
    let common_before = state.offers.common_skills.clone();
    let skills_before = state.players[0].skills.clone();
    let aa_before = state.offers.advanced_actions.clone();
    let pending_before = match &state.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) => (r.level, r.drawn_skills.clone(), r.phase),
        other => panic!("expected level 4 LevelUpReward, got {other:?}"),
    };
    let err = apply_legal_action(&mut state, &mut reject_undo, 0, &reclaim_action, legal_l4.epoch)
        .unwrap_err();
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert_eq!(state.action_epoch, epoch_before);
    assert_eq!(state.offers.common_skills, common_before);
    assert_eq!(state.players[0].skills, skills_before);
    assert_eq!(state.offers.advanced_actions, aa_before);
    assert_eq!(reject_undo.depth(), 1);
    assert!(!reject_undo.is_checkpoint_active());
    match &state.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) => {
            assert_eq!((r.level, r.drawn_skills.clone(), r.phase), pending_before);
        }
        other => panic!("rejected ChooseLevelUpSkill must preserve pending reward, got {other:?}"),
    }

    // Finish Tovak's level 4 pick and Higher-Level Draft so Goldyx can pick Tovak's token.
    let epoch_l4 = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
        epoch_l4,
    )
    .unwrap();
    loop {
        let draft_actions = enumerate_legal_actions(&state, 0);
        if let Some(claim) = draft_actions.actions.iter().find(|a| {
            matches!(
                a,
                LegalAction::ResolveHigherLevelDraft {
                    action: HigherLevelDraftAction::ClaimFreeAdvancedAction { .. }
                }
            )
        }) {
            apply_legal_action(&mut state, &mut undo, 0, claim, draft_actions.epoch).unwrap();
            continue;
        }
        let finish = LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        };
        assert!(draft_actions.actions.contains(&finish));
        apply_legal_action(&mut state, &mut undo, 0, &finish, draft_actions.epoch).unwrap();
        break;
    }

    // Goldyx can see and claim Tovak's rejected Double Time token at index 0.
    let goldyx_legal = enumerate_legal_actions(&state, 1);
    assert!(goldyx_legal.actions.contains(&reclaim_action));
    apply_legal_action(&mut state, &mut undo, 1, &reclaim_action, goldyx_legal.epoch).unwrap();
    assert!(state.players[1].skills.contains(&rejected_skill));
    assert!(!state.players[0].skills.contains(&rejected_skill));
}

#[test]
fn level_up_common_pool_mixed_pool_preserves_indices_and_grants_lowest_aa() {
    use crate::action_pipeline::ApplyError;
    use arrayvec::ArrayVec;
    use mk_data::skills::{
        SKILL_ARYTHEA_DARK_PATHS, SKILL_GOLDYX_FLIGHT, SKILL_GOLDYX_FREEZING_POWER,
        SKILL_GOLDYX_POTION_MAKING, SKILL_GOLDYX_SOURCE_OPENING, SKILL_TOVAK_DOUBLE_TIME,
    };
    use mk_types::ids::SkillId;
    use mk_types::pending::{LevelUpRewardPhase, PendingLevelUpReward};

    let mut state = crate::setup::create_two_player_game(42, Hero::Tovak, Hero::Goldyx);
    state.round_phase = RoundPhase::PlayerTurns;
    let lowest_aa = state.offers.advanced_actions.last().unwrap().clone();
    let expected_deck_top = state.decks.advanced_action_deck[0].clone();

    let own_0 = SkillId::from(SKILL_GOLDYX_FLIGHT);
    let foreign_1 = SkillId::from(SKILL_TOVAK_DOUBLE_TIME);
    let own_2 = SkillId::from(SKILL_GOLDYX_SOURCE_OPENING);
    let foreign_3 = SkillId::from(SKILL_ARYTHEA_DARK_PATHS);
    state.offers.common_skills = vec![
        own_0.clone(),
        foreign_1.clone(),
        own_2.clone(),
        foreign_3.clone(),
    ];

    let mut drawn_skills = ArrayVec::new();
    let drawn_0 = SkillId::from(SKILL_GOLDYX_FREEZING_POWER);
    let drawn_1 = SkillId::from(SKILL_GOLDYX_POTION_MAKING);
    drawn_skills.push(drawn_0.clone());
    drawn_skills.push(drawn_1.clone());
    state.players[1].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills,
        phase: LevelUpRewardPhase::SelectSkill,
    }));

    // Enumeration must skip indices 0 and 2 without shifting indices 1 and 3.
    let legal = enumerate_legal_actions(&state, 1);
    let common_indices: Vec<usize> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ChooseLevelUpSkill {
                skill_index,
                from_common_pool: true,
            } => Some(*skill_index),
            _ => None,
        })
        .collect();
    assert_eq!(common_indices, vec![1, 3]);

    // Direct application of own-hero indices 0 and 2 must fail closed atomically.
    let mut undo = UndoStack::new();
    undo.save(&state);
    let epoch_before = state.action_epoch;
    let common_before = state.offers.common_skills.clone();
    let aa_before = state.offers.advanced_actions.clone();
    for own_idx in [0, 2] {
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ChooseLevelUpSkill {
                skill_index: own_idx,
                from_common_pool: true,
            },
            legal.epoch,
        )
        .unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.action_epoch, epoch_before);
        assert_eq!(state.offers.common_skills, common_before);
        assert_eq!(state.offers.advanced_actions, aa_before);
        assert!(state.players[1].skills.is_empty());
        assert_eq!(undo.depth(), 1);
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::LevelUpReward(ref r))
                if r.level == 2 && r.phase == LevelUpRewardPhase::SelectSkill
        ));
    }

    // Selecting real index 3 acquires Arythea's skill (not index 1) and grants lowest AA.
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 3,
            from_common_pool: true,
        },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].skills, vec![foreign_3]);
    assert_eq!(
        state.offers.common_skills,
        vec![own_0, foreign_1, own_2, drawn_0, drawn_1]
    );
    assert_eq!(state.players[1].deck.first(), Some(&lowest_aa));
    assert!(!state.offers.advanced_actions.contains(&lowest_aa));
    assert_eq!(state.offers.advanced_actions.first(), Some(&expected_deck_top));
}
