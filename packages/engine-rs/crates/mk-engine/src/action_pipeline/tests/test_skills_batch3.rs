use super::*;
use mk_data::cards::{CARD_CIRCLET_OF_PROFICIENCY, CARD_MARCH, CARD_TRANQUILITY};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::skills::{
    SKILL_GOLDYX_SOURCE_OPENING, SKILL_KRANG_MANA_ENHANCEMENT, SKILL_KRANG_MASTER_OF_CHAOS,
    SKILL_TOVAK_MANA_OVERLOAD,
};
use mk_data::units::UNIT_HERBALIST;

// =========================================================================
// Batch 3: Mana Overload
// =========================================================================

#[test]
fn mana_overload_creates_color_choice() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Should have a pending choice with 5 options (Red, Blue, Green, White, Black)
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => {
            assert_eq!(c.options.len(), 5);
            assert!(matches!(c.resolution, mk_types::pending::ChoiceResolution::ManaOverloadColorSelect));
        }
        other => panic!("Expected ManaOverloadColorSelect pending, got {:?}", other),
    }
}

#[test]
fn mana_overload_color_select_sets_center() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose Red (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    // Center should be set with Red
    let center = state
        .interactive_skill_center
        .iter()
        .find(|p| p.skill_id.as_str() == mk_data::skills::SKILL_TOVAK_MANA_OVERLOAD)
        .expect("center placement should be set");
    assert_eq!(
        center.payload,
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red
        }
    );
    assert_eq!(center.owner_id.as_str(), "player_0");
}

#[test]
fn mana_overload_color_select_gains_mana_token() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    let initial_mana = state.players[0].pure_mana.len();
    // Choose Blue (index 1) — the GainMana effect resolves via queue
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 }, epoch).unwrap();
    // Should have gained 1 blue mana token
    assert_eq!(state.players[0].pure_mana.len(), initial_mana + 1);
    assert_eq!(state.players[0].pure_mana.last().unwrap().color, ManaColor::Blue);
}

#[test]
fn mana_overload_trigger_on_matching_color() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose Green (index 2)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 2 }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));

    // Switch to player_1 and give them a green mana token + march card
    switch_to_player_1(&mut state);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let initial_move = state.players[1].move_points;
    // Play march powered (needs green = matches Mana Overload's color)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    // March powered = 4 move, Mana Overload trigger = +4 move → 8 total
    assert_eq!(state.players[1].move_points, initial_move + 4 + 4);
    // Center should be cleared
    assert!(state.interactive_skill_center.is_empty());
}

#[test]
fn mana_overload_no_trigger_wrong_color() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose Red (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));

    // Player 1 powers march with GREEN (not Red) → no trigger
    switch_to_player_1(&mut state);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    // March powered = 4 move, no bonus (wrong color)
    assert_eq!(state.players[1].move_points, 4);
    // Center should still be set
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));
}

#[test]
fn mana_overload_skill_flipped_after_activation() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose any color
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    // Skill should be flipped
    assert!(state.players[0].skill_flip_state.flipped_skills.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_MANA_OVERLOAD));
}

// =========================================================================
// Batch 3: Mana Enhancement
// =========================================================================

#[test]
fn mana_enhancement_trigger_on_basic_mana() {
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let initial_green_crystals = state.players[0].crystals.green;
    let mut undo = UndoStack::new();
    // Play march powered with green mana
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    // Should gain 1 green crystal
    assert_eq!(state.players[0].crystals.green, initial_green_crystals + 1);
    // Center should be set
    let center = state
        .interactive_skill_center
        .iter()
        .find(|p| p.skill_id.as_str() == mk_data::skills::SKILL_KRANG_MANA_ENHANCEMENT)
        .expect("center placement should be set");
    assert_eq!(
        center.payload,
        InteractiveSkillPayload::ManaEnhancement {
            marked_color: mk_types::enums::BasicManaColor::Green,
        }
    );
}

#[test]
fn mana_enhancement_no_trigger_gold_mana() {
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    // Give gold mana token (not a basic color)
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Gold,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let initial_crystals = state.players[0].crystals;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    // No crystal gain (gold mana not basic)
    assert_eq!(state.players[0].crystals, initial_crystals);
    assert!(state.interactive_skill_center.is_empty());
}

#[test]
fn mana_enhancement_return_gives_mana_token() {
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaEnhancement { .. })));

    // Player 1 returns the skill
    switch_to_player_1(&mut state);
    let initial_p1_mana = state.players[1].pure_mana.len();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
        }, epoch).unwrap();
    // Player 1 should gain 1 green mana token
    assert_eq!(state.players[1].pure_mana.len(), initial_p1_mana + 1);
    assert_eq!(state.players[1].pure_mana.last().unwrap().color, ManaColor::Green);
    // Center should be cleared
    assert!(state.interactive_skill_center.is_empty());
}

#[test]
fn mana_enhancement_cooldown() {
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    // Should be in used_this_round cooldown
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_KRANG_MANA_ENHANCEMENT));

    // Second powered play should NOT trigger again
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let green_crystals_after_first = state.players[0].crystals.green;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    // Crystals unchanged (cooldown prevents second trigger)
    assert_eq!(state.players[0].crystals.green, green_crystals_after_first);
}

// =========================================================================
// Batch 3: Source Opening
// =========================================================================

#[test]
fn source_opening_creates_die_select() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    // Ensure there are available dice
    assert!(!state.source.dice.is_empty());
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => {
            // Options = number of in-Source dice (including depleted) + 1 skip
            let available = state.source.dice.iter()
                .filter(|d| crate::mana::is_in_source(&state, d))
                .count();
            assert!(matches!(c.resolution, mk_types::pending::ChoiceResolution::SourceOpeningDieSelect { .. }));
            assert_eq!(c.options.len(), available + 1); // +1 for skip
        }
        other => panic!("Expected SourceOpeningDieSelect pending, got {:?}", other),
    }
}

#[test]
fn source_opening_skip_reroll_sets_center() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    // Choose skip (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    // Center should be set
    let center = state
        .interactive_skill_center
        .iter()
        .find(|p| p.skill_id.as_str() == mk_data::skills::SKILL_GOLDYX_SOURCE_OPENING)
        .expect("Source Opening placement should be in center");
    assert_eq!(center.owner_id.as_str(), "player_0");
    assert_eq!(center.payload, InteractiveSkillPayload::SourceOpening);
}

#[test]
fn source_opening_reroll_die_sets_center() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    let initial_rng_counter = state.rng.counter;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    // Choose first die (index 1, since index 0 is Skip)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 }, epoch).unwrap();
    // Center should be set
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| p.payload == InteractiveSkillPayload::SourceOpening));
    // RNG should have been consumed (reroll)
    assert!(state.rng.counter > initial_rng_counter);
}

#[test]
fn source_opening_return_grants_extra_die() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    // Skip reroll (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();

    // Player 1 returns the skill
    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }, epoch).unwrap();
    // Player 1 should have ExtraSourceDie modifier
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::ExtraSourceDie })
        && m.created_by_player_id.as_str() == "player_1"
    ));
}

#[test]
fn source_opening_no_dice_skips_to_center() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    // Clear all dice so none are available
    state.source.dice.clear();
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    // Should skip straight to center (no pending choice)
    assert!(state.players[0].pending.active.is_none());
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| p.payload == InteractiveSkillPayload::SourceOpening));
}

// =========================================================================
// Batch 3: Master of Chaos
// =========================================================================

#[test]
fn master_of_chaos_initial_position_set() {
    let mut state = create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    let skill_id = mk_types::ids::SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].skills.push(skill_id.clone());
    // Initialize MoC state (simulating skill acquisition)
    init_master_of_chaos_if_needed(&mut state, 0, &skill_id);
    assert!(state.players[0].master_of_chaos_state.is_some());
}

#[test]
fn master_of_chaos_circlet_powered_sets_undo_checkpoint() {
    let mut state = setup_playing_game(vec![CARD_CIRCLET_OF_PROFICIENCY]);
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)];
    let mut undo = UndoStack::new();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert!(
        undo.can_undo(),
        "Playing Circlet powered should save a reversible snapshot before the skill choice"
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
        epoch,
    )
    .unwrap();

    assert!(
        state.players[0].master_of_chaos_state.is_some(),
        "Master of Chaos wheel state should be initialized on powered Circlet acquisition"
    );
    assert!(
        !undo.can_undo(),
        "Acquiring Master of Chaos via powered Circlet must set an undo checkpoint"
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(a, LegalAction::Undo)),
        "LegalAction::Undo must not be offered after random Master of Chaos wheel roll"
    );
}

#[test]
fn master_of_chaos_rotates_clockwise() {
    assert_eq!(rotate_clockwise(ManaColor::Blue), ManaColor::Green);
    assert_eq!(rotate_clockwise(ManaColor::Green), ManaColor::Black);
    assert_eq!(rotate_clockwise(ManaColor::Black), ManaColor::White);
    assert_eq!(rotate_clockwise(ManaColor::White), ManaColor::Red);
    assert_eq!(rotate_clockwise(ManaColor::Red), ManaColor::Gold);
    assert_eq!(rotate_clockwise(ManaColor::Gold), ManaColor::Blue);
}

#[test]
fn master_of_chaos_white_gives_influence_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    // Set position to Black so rotating lands on White = Influence 2
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Black,
        free_rotate_available: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    assert_eq!(state.players[0].influence_points, 2);
    assert_eq!(state.players[0].master_of_chaos_state.as_ref().unwrap().position, ManaColor::White);
}

#[test]
fn master_of_chaos_green_gives_move_1() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    // Set position to Blue so rotating lands on Green
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Blue,
        free_rotate_available: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    assert_eq!(state.players[0].move_points, 1);
    assert_eq!(state.players[0].master_of_chaos_state.as_ref().unwrap().position, ManaColor::Green);
}

#[test]
fn master_of_chaos_gold_gives_choice() {
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS, &[ENEMY_PROWLERS],
    );
    // Use Attack phase so melee option is resolvable
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    // Set position to Red so rotating lands on Gold
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Red,
        free_rotate_available: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    // In combat, Move and Influence are filtered out → 3 options remain (Block, Ranged, Melee)
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => {
            assert_eq!(c.options.len(), 3);
            assert!(matches!(c.resolution, mk_types::pending::ChoiceResolution::MasterOfChaosGoldChoice));
        }
        other => panic!("Expected MasterOfChaosGoldChoice pending, got {:?}", other),
    }
}

#[test]
fn master_of_chaos_once_per_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Blue,
        free_rotate_available: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    // Used this turn
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS));
    // Second activation should not be available
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
    ));
}

// =========================================================================
// Batch 3: Effect detection helpers
// =========================================================================

// =========================================================================
// Batch 3 Edge Cases: Mana Overload
// =========================================================================

#[test]
fn mana_overload_no_trigger_on_basic_play() {
    // Playing a card as basic (not powered) should NOT trigger Mana Overload
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose Red (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));

    // Player 1 plays march BASIC (not powered) → should NOT trigger
    switch_to_player_1(&mut state);
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    let initial_move = state.players[1].move_points;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::PlayCardBasic {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
        }, epoch).unwrap();
    // March basic = 2 move, no overload bonus
    assert_eq!(state.players[1].move_points, initial_move + 2);
    // Center should still be set
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));
}

#[test]
fn mana_overload_no_trigger_on_effect_without_applicable_type() {
    // Powered effect with only Heal/Draw (no Move/Influence/Attack/Block) → no trigger
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose White (index 3)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 3 }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));

    // Player 1 powers "tranquility" (White card: powered = Heal 2 → no Move/Influence/Attack/Block)
    switch_to_player_1(&mut state);
    state.players[1].hand = vec![CardId::from(CARD_TRANQUILITY)];
    state.players[1].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::White,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_TRANQUILITY),
            mana_color: Some(mk_types::enums::BasicManaColor::White),
        }, epoch).unwrap();
    // Center should still be set (no applicable bonus type)
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));
}

#[test]
fn mana_overload_no_trigger_on_gold_mana() {
    // Powering with a Gold mana token should NOT match any Mana Overload color
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose Green (index 2)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 2 }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));

    // Player 1 powers march with Gold mana (not Green)
    switch_to_player_1(&mut state);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Gold,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    // March powered = 4 move, no overload bonus (Gold mana used, not Green)
    assert_eq!(state.players[1].move_points, 4);
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));
}

#[test]
fn mana_overload_round_cooldown() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Should be on round cooldown (Interactive = used_this_round)
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_MANA_OVERLOAD));
}

// =========================================================================
// Batch 3 Edge Cases: Mana Enhancement
// =========================================================================

#[test]
fn mana_enhancement_trigger_on_unit_activation() {
    // Mana Enhancement should trigger when Krang spends basic mana to activate a unit
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);

    // Outside combat with a wound in hand, so Herbalist's Heal has a target
    // (healing is not allowed during combat).
    use mk_types::state::PlayerUnit;
    state.players[0].hand.push(CardId::from(mk_data::cards::CARD_WOUND));

    // Add a unit with Green mana cost (Herbalist — Heal 2, costed Green)
    state.players[0].units.push(PlayerUnit {
        unit_id: mk_types::ids::UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    // Give Krang a green mana token for the unit cost
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let initial_green_crystals = state.players[0].crystals.green;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            ability_index: 0,
        }, epoch).unwrap();
    // Should gain 1 green crystal from Mana Enhancement
    assert_eq!(state.players[0].crystals.green, initial_green_crystals + 1);
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaEnhancement { .. })));
}

#[test]
fn mana_enhancement_no_trigger_on_unit_gold_mana() {
    const UNIT_INSTANCE_0: &str = "unit_0";

    // Paid unit activation paid with Gold (wild) mana should consume Gold and NOT trigger Mana Enhancement.
    let (mut state, _undo) =
        setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.source.dice.clear();
    state.players[0].crystals.green = 0;

    // Outside combat with a wound in hand so Herbalist's paid Heal 2 (Green cost) is usable.
    use mk_types::state::PlayerUnit;
    state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)];
    state.players[0].units.push(PlayerUnit {
        unit_id: mk_types::ids::UnitId::from(UNIT_HERBALIST),
        instance_id: mk_types::ids::UnitInstanceId::from(UNIT_INSTANCE_0),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    // Give only Gold mana so the Green cost MUST be paid with Gold.
    state.players[0].pure_mana = vec![mk_types::state::ManaToken {
        color: ManaColor::Gold,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    let initial_crystals = state.players[0].crystals;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from(UNIT_INSTANCE_0),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    // Gold payment must actually be consumed and the heal must apply.
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Herbalist activation must consume the Gold token"
    );
    assert!(
        state.players[0].hand.is_empty(),
        "Herbalist Heal 2 should remove the wound from hand"
    );
    // No crystal gain and no center placement (Gold is not a basic color).
    assert_eq!(state.players[0].crystals, initial_crystals);
    assert!(state.interactive_skill_center.is_empty());
}

#[test]
fn mana_enhancement_expires_at_owner_turn_start() {
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    // Trigger Mana Enhancement
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_MARCH),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaEnhancement { .. })));

    // Simulate advance_turn twice: player_0 → player_1 → back to player_0
    // First advance: player_0 to player_1 (mana enhancement should persist)
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    crate::end_turn::advance_turn_pub(&mut state, 0);
    // Now it's player_1's turn. Center should still exist because it's not owner's turn yet.
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaEnhancement { .. })));

    // Second advance: player_1 to player_0 (should expire)
    state.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    crate::end_turn::advance_turn_pub(&mut state, 1);
    // Now it's player_0 (Krang) again. Center should be cleared.
    assert!(state.interactive_skill_center.is_empty());
}

// =========================================================================
// Batch 3 Edge Cases: Source Opening
// =========================================================================

#[test]
fn source_opening_no_crystal_when_no_extra_die_used() {
    // If returning player doesn't use the extra die, no crystal is granted
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    let skip_idx = 0;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: skip_idx }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| p.payload == InteractiveSkillPayload::SourceOpening));

    // Player 1 returns the skill
    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }, epoch).unwrap();

    // Player 1 does NOT use any extra die — used_die_ids is empty
    let initial_crystals = state.players[0].crystals;

    // End turn for player 1 (simulate by calling check_source_opening_crystal directly)
    let got_crystal = crate::end_turn::check_source_opening_crystal(&mut state, 1);
    assert!(!got_crystal);
    // Goldyx should NOT have gained any crystals
    assert_eq!(state.players[0].crystals, initial_crystals);
}

#[test]
fn source_opening_gold_normal_plus_basic_grants_basic_crystal_and_blocks_second_gold() {
    // Source Opening's extra die must be a basic color; Gold can only use the normal slot.
    // When both a basic die (die_0, Red) and a Gold die (die_1) are spent, Goldyx still
    // receives the Red crystal for the basic die and a second Gold die cannot be spent.
    const DIE_0: &str = "die_0";
    const DIE_1: &str = "die_1";
    const DIE_2: &str = "die_2";

    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    // Set up source dice: one basic + two gold
    state.source.dice = vec![
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_0),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_1),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_2),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    let skip_idx = 0;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: skip_idx }, epoch).unwrap();

    // Player 1 returns
    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }, epoch).unwrap();

    // Spending Gold (die_1, normal slot) blocks a 2nd Gold die (die_2) while keeping basic (die_0) spendable.
    assert!(crate::mana::spend_source_die(&mut state, 1, DIE_1));
    assert!(!crate::mana::spend_source_die(&mut state, 1, DIE_2));
    assert!(crate::mana::spend_source_die(&mut state, 1, DIE_0));

    let initial_crystals = state.players[0].crystals;
    let got_crystal = crate::end_turn::check_source_opening_crystal(&mut state, 1);
    assert!(got_crystal);
    assert_eq!(state.players[0].crystals.red, initial_crystals.red + 1);
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_0
    ));
}

#[test]
fn source_opening_no_crystal_when_only_normal_die_used() {
    // If returning player had already used their normal die before returning,
    // and uses no additional die after return, no crystal is granted.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    let skip_idx = 0;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: skip_idx }, epoch).unwrap();

    switch_to_player_1(&mut state);
    // Player 1 uses their normal die BEFORE returning (baseline)
    let die_id = state.source.dice[0].id.clone();
    state.players[1].used_die_ids.push(die_id);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }, epoch).unwrap();

    // No additional die used after return — extra_dice_used = 1 - 1 = 0
    let initial_crystals = state.players[0].crystals;
    let got_crystal = crate::end_turn::check_source_opening_crystal(&mut state, 1);
    assert!(!got_crystal);
    assert_eq!(state.players[0].crystals, initial_crystals);
}

#[test]
fn source_opening_crystal_capped_at_max() {
    // If Goldyx is at max crystals for the die color, no extra crystal gained
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    // Set Goldyx to max red crystals
    state.players[0].crystals.red = 3;
    // Ensure source has a red die
    state.source.dice = vec![
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from("die_0"),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from("die_1"),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    let skip_idx = 0;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: skip_idx }, epoch).unwrap();

    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }, epoch).unwrap();

    // Player 1 uses 2 dice: die_0 (normal) + die_1 (red, extra)
    state.players[1].used_die_ids.push(mk_types::ids::SourceDieId::from("die_0"));
    state.players[1].used_die_ids.push(mk_types::ids::SourceDieId::from("die_1"));
    state.source.dice[0].taken_by_player_id = Some(mk_types::ids::PlayerId::from("player_1"));
    state.source.dice[1].taken_by_player_id = Some(mk_types::ids::PlayerId::from("player_1"));

    let got_crystal = crate::end_turn::check_source_opening_crystal(&mut state, 1);
    // Crystal was granted but capped at 3 (gain_crystal handles overflow)
    if got_crystal {
        assert_eq!(state.players[0].crystals.red, 3); // Still 3 (capped)
    }
}

#[test]
fn source_opening_pending_return_cleared_after_end_turn_no_extra_die() {
    // If returning player doesn't use extra die, pending Source Opening settlement is cleared at end of turn.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    let skip_idx = 0;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: skip_idx }, epoch).unwrap();

    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }, epoch).unwrap();
    assert!(state.interactive_skill_center.is_empty());
    assert_eq!(state.pending_source_opening_returns.len(), 1);

    // End turn check with no extra die → should clear pending settlement
    let got_crystal = crate::end_turn::check_source_opening_crystal(&mut state, 1);
    assert!(!got_crystal);
    assert!(state.pending_source_opening_returns.is_empty());
}

#[test]
fn source_opening_return_tracks_returning_player() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    let skip_idx = 0;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: skip_idx }, epoch).unwrap();

    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }, epoch).unwrap();

    assert!(state.interactive_skill_center.is_empty());
    let returned = state
        .pending_source_opening_returns
        .first()
        .expect("returned Source Opening settlement should exist");
    assert_eq!(returned.returning_player_id.as_str(), "player_1");
    assert_eq!(returned.owner_id.as_str(), "player_0");
}

#[test]
fn source_opening_skill_flipped_on_owner() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);
    let skip_idx = 0;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: skip_idx }, epoch).unwrap();

    // Skill should be flipped on the owner
    assert!(state.players[0].skill_flip_state.flipped_skills.iter()
        .any(|s| s.as_str() == SKILL_GOLDYX_SOURCE_OPENING));
}

// =========================================================================
// Batch 3 Edge Cases: Master of Chaos
// =========================================================================

#[test]
fn master_of_chaos_green_to_black_ranged_coldfire_1() {
    // Green→Black gives Ranged ColdFire Attack 1 (requires combat)
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS, &[ENEMY_PROWLERS],
    );
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Green,
        free_rotate_available: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    assert_eq!(state.players[0].master_of_chaos_state.as_ref().unwrap().position, ManaColor::Black);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.cold_fire, 1);
}

#[test]
fn master_of_chaos_white_to_red_attack_2() {
    // White→Red gives Melee Attack 2 (requires combat)
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS, &[ENEMY_PROWLERS],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::White,
        free_rotate_available: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    assert_eq!(state.players[0].master_of_chaos_state.as_ref().unwrap().position, ManaColor::Red);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 2);
}

#[test]
fn master_of_chaos_gold_to_blue_block_3() {
    // Gold→Blue gives Block 3 (requires combat)
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS, &[ENEMY_PROWLERS],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Gold,
        free_rotate_available: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    assert_eq!(state.players[0].master_of_chaos_state.as_ref().unwrap().position, ManaColor::Blue);
    assert_eq!(state.players[0].combat_accumulator.block, 3);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 3);
}

#[test]
fn master_of_chaos_gold_choice_filters_outside_combat() {
    // Outside combat, Gold choice should only show Move + Influence (2 options)
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Red,
        free_rotate_available: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    // Not in combat → Block, Attack, Ranged ColdFire all filtered → only Move + Influence
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => {
            assert_eq!(c.options.len(), 2, "Gold choice outside combat should have 2 options (Move + Influence)");
        }
        other => panic!("Expected choice pending, got {:?}", other),
    }
    // Resolve with Influence (index 1)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 }, epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 2);
}

#[test]
fn master_of_chaos_free_rotate_window_opens_on_turn_reset() {
    // After a turn where MoC was NOT used, free_rotate_available should be set to true
    let (mut state, _undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Blue,
        free_rotate_available: false,
    });
    // Simulate end-turn reset (skill was NOT used)
    crate::end_turn::reset_player_turn(&mut state, 0);
    let moc = state.players[0].master_of_chaos_state.as_ref().unwrap();
    assert!(moc.free_rotate_available, "free_rotate should open when skill not used");
}

#[test]
fn master_of_chaos_free_rotate_not_opened_when_used() {
    // After a turn where MoC WAS used, free_rotate_available should stay false
    let (mut state, _undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Green,
        free_rotate_available: false,
    });
    state.players[0].skill_cooldowns.used_this_turn.push(
        mk_types::ids::SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS));
    crate::end_turn::reset_player_turn(&mut state, 0);
    let moc = state.players[0].master_of_chaos_state.as_ref().unwrap();
    assert!(!moc.free_rotate_available, "free_rotate should NOT open when skill was used");
}

#[test]
fn master_of_chaos_free_rotate_at_turn_start_and_double_step() {
    // Turn 1: Krang has MoC at Gold, skips MoC, plays March, ends turn.
    // Turn 2: RotateMasterOfChaosFree is offered -> advances Gold -> Blue with NO Block 3 bonus,
    // and does NOT mark MoC used_this_turn so UseSkill(MoC) can still rotate Blue -> Green (+1 Move).
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Gold,
        free_rotate_available: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    // Turn 2 start: free rotate must be offered.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::RotateMasterOfChaosFree),
        "RotateMasterOfChaosFree should be offered at start of turn 2"
    );

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RotateMasterOfChaosFree,
        legal.epoch,
    )
    .unwrap();

    let moc = state.players[0].master_of_chaos_state.as_ref().unwrap();
    assert_eq!(moc.position, ManaColor::Blue);
    assert!(!moc.free_rotate_available);
    assert_eq!(state.players[0].move_points, 0);
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS),
        "Free rotation must not consume Master of Chaos once-per-turn cooldown"
    );

    // Master of Chaos is still usable this same turn for a 2nd step (Blue -> Green = Move 1).
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_after.actions.contains(&LegalAction::RotateMasterOfChaosFree),
        "RotateMasterOfChaosFree must only be usable once per turn"
    );
    assert!(
        legal_after.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS
        )),
        "UseSkill(MasterOfChaos) should still be available after free rotation"
    );

    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    let moc = state.players[0].master_of_chaos_state.as_ref().unwrap();
    assert_eq!(moc.position, ManaColor::Green);
    assert_eq!(state.players[0].move_points, 1);
}

#[test]
fn master_of_chaos_used_on_turn_1_does_not_offer_free_rotate_on_turn_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Blue,
        free_rotate_available: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];

    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    assert!(
        !state.players[0]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::RotateMasterOfChaosFree),
        "RotateMasterOfChaosFree must NOT be offered after using MoC on turn 1"
    );
}

#[test]
fn master_of_chaos_free_rotate_window_closes_mid_turn() {
    use mk_data::skills::SKILL_ARYTHEA_MOTIVATION;
    use mk_data::tactics::TACTIC_EARLY_BIRD;
    use mk_types::hex::HexCoord;

    let make_turn_start = || {
        let (mut state, undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
        state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
            position: ManaColor::Blue,
            free_rotate_available: true,
        });
        state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        (state, undo)
    };

    // 1. Card play closes the window.
    {
        let (mut state, mut undo) = make_turn_start();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { .. })
        });
        assert!(!state.players[0].master_of_chaos_state.as_ref().unwrap().free_rotate_available);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    }

    // 2. Move closes the window.
    {
        let (mut state, mut undo) = make_turn_start();
        state.players[0].move_points = 4;
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::Move { .. }));
        assert!(!state.players[0].master_of_chaos_state.as_ref().unwrap().free_rotate_available);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    }

    // 3. Entering combat (ChallengeRampaging) closes the window.
    {
        let (mut state, mut undo) = make_turn_start();
        let adj = HexCoord::new(1, 0);
        if let Some(hex) = state.map.hexes.get_mut(&adj.key()) {
            hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            hex.enemies.push(mk_types::state::HexEnemy {
                token_id: mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
                color: EnemyColor::Green,
                is_revealed: true,
            });
        }
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ChallengeRampaging { .. })
        });
        assert!(!state.players[0].master_of_chaos_state.as_ref().unwrap().free_rotate_available);
    }

    // 4. Using another skill (even OncePerRound Motivation) closes the window.
    {
        let (mut state, mut undo) = make_turn_start();
        state.players[0]
            .skills
            .push(mk_types::ids::SkillId::from(SKILL_ARYTHEA_MOTIVATION));
        activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
        assert!(!state.players[0].master_of_chaos_state.as_ref().unwrap().free_rotate_available);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    }

    // 5. Declaring rest closes the window.
    {
        let (mut state, mut undo) = make_turn_start();
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::DeclareRest));
        assert!(!state.players[0].master_of_chaos_state.as_ref().unwrap().free_rotate_available);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    }

    // 6. Site/unit action (BeginInteraction) closes the window.
    {
        let (mut state, mut undo) = make_turn_start();
        let pos = state.players[0].position.unwrap();
        if let Some(hex) = state.map.hexes.get_mut(&pos.key()) {
            hex.site = Some(Site {
                site_type: SiteType::Village,
                owner: None,
                is_conquered: false,
                is_burned: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            });
        }
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::BeginInteraction)
        });
        assert!(!state.players[0].master_of_chaos_state.as_ref().unwrap().free_rotate_available);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    }

    // 7. Announcing end of round closes the window.
    {
        let (mut state, mut undo) = make_turn_start();
        state.players[0].deck.clear();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::AnnounceEndOfRound)
        });
        assert!(!state.players[0].master_of_chaos_state.as_ref().unwrap().free_rotate_available);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    }
}

#[test]
fn master_of_chaos_free_rotate_survives_round_boundary() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Red,
        free_rotate_available: false,
    });
    // Keep 2 cards in hand so playing 1 still allows EndTurn (not forced ForfeitTurn).
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    state.players[0].deck.clear();
    // Dummy deck empty so round ends after Krang's final turn.
    if let Some(ref mut dummy) = state.dummy_player {
        dummy.deck.clear();
    }
    state.end_of_round_announced_by = Some(mk_types::ids::PlayerId::from(
        crate::dummy_player::DUMMY_PLAYER_ID,
    ));
    state.players_with_final_turn = vec![state.players[0].id.clone()];

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    assert_eq!(state.round, 2);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    let moc = state.players[0].master_of_chaos_state.as_ref().unwrap();
    assert_eq!(moc.position, ManaColor::Red);
    assert!(
        moc.free_rotate_available,
        "free_rotate_available must survive round boundary"
    );

    // Must NOT be offered during TacticsSelection.
    let legal_tactics = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_tactics.actions.contains(&LegalAction::RotateMasterOfChaosFree));

    // Select a tactic to enter Round 2 Turn 1 (hand drawn, normal turn).
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SelectTactic { .. })
    });
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    let legal_r2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal_r2.actions.contains(&LegalAction::RotateMasterOfChaosFree),
        "RotateMasterOfChaosFree must be offered on Round 2 Turn 1 after tactic selection"
    );
}

#[test]
fn master_of_chaos_free_rotate_is_undoable() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Blue,
        free_rotate_available: true,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RotateMasterOfChaosFree,
        legal.epoch,
    )
    .unwrap();

    assert_eq!(
        state.players[0].master_of_chaos_state.as_ref().unwrap().position,
        ManaColor::Green
    );
    assert!(
        !state.players[0]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available
    );
    assert!(undo.can_undo());

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::Undo));

    let moc = state.players[0].master_of_chaos_state.as_ref().unwrap();
    assert_eq!(moc.position, ManaColor::Blue);
    assert!(moc.free_rotate_available);
    let legal_after_undo = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_after_undo
        .actions
        .contains(&LegalAction::RotateMasterOfChaosFree));
}

#[test]
fn master_of_chaos_forfeit_and_skipped_turn_do_not_open_free_rotate() {
    const PLAYER_0: &str = "player_0";
    const PLAYER_1: &str = "player_1";

    // 1. ForfeitTurn must not open free_rotate_available when it was false.
    {
        let (mut state, mut undo) = setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
        state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
            position: ManaColor::Blue,
            free_rotate_available: false,
        });
        state.players[0].hand.clear();
        state.players[0].deck.clear();
        state.end_of_round_announced_by = Some(mk_types::ids::PlayerId::from(PLAYER_1));
        state.players_with_final_turn = vec![mk_types::ids::PlayerId::from(PLAYER_0)];

        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::ForfeitTurn));
        assert!(
            !state.players[0]
                .master_of_chaos_state
                .as_ref()
                .unwrap()
                .free_rotate_available,
            "ForfeitTurn must not open free_rotate_available"
        );
    }

    // 2. Skipped turn (ROUND_ORDER_TOKEN_FLIPPED without TOOK_TURN_IN_ADVANCE) must not open it.
    {
        let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_KRANG_MASTER_OF_CHAOS);
        state.players[1].hero = Hero::Krang;
        state.players[1].skills.push(mk_types::ids::SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS));
        state.players[1].master_of_chaos_state = Some(MasterOfChaosState {
            position: ManaColor::White,
            free_rotate_available: false,
        });
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { .. })
        });
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

        assert!(
            !state.players[1]
                .master_of_chaos_state
                .as_ref()
                .unwrap()
                .free_rotate_available,
            "Flipped-token skipped turn must not open free_rotate_available"
        );
    }

    // 3. IS_OUT_OF_TURN_LIMITED_COMBAT must never offer RotateMasterOfChaosFree,
    //    and cleanup_limited_combat_turn must not falsely open free_rotate_available
    //    while preserving an already-open window.
    {
        let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MASTER_OF_CHAOS);
        state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
            position: ManaColor::Blue,
            free_rotate_available: true,
        });
        state.players[0]
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.contains(&LegalAction::RotateMasterOfChaosFree),
            "RotateMasterOfChaosFree must not be offered during IS_OUT_OF_TURN_LIMITED_COMBAT"
        );
        crate::end_turn::cleanup_limited_combat_turn(&mut state, 0);
        assert!(
            state.players[0]
                .master_of_chaos_state
                .as_ref()
                .unwrap()
                .free_rotate_available,
            "cleanup_limited_combat_turn must preserve an already-open free_rotate_available"
        );

        state.players[0]
            .master_of_chaos_state
            .as_mut()
            .unwrap()
            .free_rotate_available = false;
        state.players[0]
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
        crate::end_turn::cleanup_limited_combat_turn(&mut state, 0);
        assert!(
            !state.players[0]
                .master_of_chaos_state
                .as_ref()
                .unwrap()
                .free_rotate_available,
            "cleanup_limited_combat_turn must not open free_rotate_available when it was false"
        );
    }
}

// =========================================================================
// Batch 3: Effect detection helpers
// =========================================================================

#[test]
fn effect_has_move_detects_gain_move() {
    use mk_types::effect::CardEffect;
    assert!(crate::card_play::effect_has_move(&CardEffect::GainMove { amount: 2 }));
    assert!(!crate::card_play::effect_has_move(&CardEffect::GainAttack {
        amount: 2, combat_type: CombatType::Melee, element: Element::Physical
    }));
}

#[test]
fn effect_has_attack_detects_compound() {
    use mk_types::effect::CardEffect;
    let compound = CardEffect::Compound {
        effects: vec![
            CardEffect::GainMove { amount: 1 },
            CardEffect::GainAttack { amount: 2, combat_type: CombatType::Melee, element: Element::Physical },
        ],
    };
    assert!(crate::card_play::effect_has_attack(&compound));
    assert!(crate::card_play::effect_has_move(&compound));
    assert!(!crate::card_play::effect_has_block(&compound));
}

#[test]
fn effect_has_block_negative_for_gain_mana() {
    use mk_types::effect::CardEffect;
    let mana = CardEffect::GainMana { color: ManaColor::Red, amount: 1 };
    assert!(!crate::card_play::effect_has_move(&mana));
    assert!(!crate::card_play::effect_has_attack(&mana));
    assert!(!crate::card_play::effect_has_block(&mana));
    assert!(!crate::card_play::effect_has_influence(&mana));
}

#[test]
fn issue_1210_source_opening_skip_is_index_0_matching_labels() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_SOURCE_OPENING);

    // Verify client_state labels index 0 as "Skip"
    let client = crate::client_state::to_client_state(&state, &state.players[0].id);
    let pending = client.players[0].pending.as_ref().expect("pending choice");
    assert_eq!(pending.options[0], "Skip");

    // Choosing index 0 must skip without consuming RNG
    let rng_before = state.rng.counter;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.rng.counter, rng_before,
        "Choice index 0 (Skip) must not reroll a die"
    );
}

