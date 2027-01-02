use super::*;
use mk_data::cards::{
    CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_CHARM, CARD_CIRCLET_OF_PROFICIENCY,
    CARD_FIREBALL, CARD_FLAME_WALL, CARD_HORN_OF_WRATH, CARD_MANA_BOLT,
    CARD_MARCH,
    CARD_MIND_READ, CARD_OFFERING,
    CARD_PEACEFUL_MOMENT, CARD_PURE_MAGIC, CARD_RITUAL_ATTACK, CARD_SONG_OF_WIND,
    CARD_STOUT_RESOLVE, CARD_TRANQUILITY, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_PROWLERS};
use mk_data::skills::{
    SKILL_GOLDYX_SOURCE_OPENING, SKILL_KRANG_BATTLE_HARDENED, SKILL_KRANG_CURSE,
    SKILL_KRANG_MANA_ENHANCEMENT, SKILL_KRANG_MASTER_OF_CHAOS, SKILL_KRANG_SPIRIT_GUIDES,
    SKILL_TOVAK_MANA_OVERLOAD,
};
use mk_data::units::{UNIT_ALTEM_GUARDIANS, UNIT_HERBALIST};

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
    // Choose Green (index 2)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 2 }, epoch).unwrap();
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| matches!(p.payload, InteractiveSkillPayload::ManaOverload { .. })));

    // Player 1 powers "tranquility" (Green card: powered = Heal 2 → no Move/Influence/Attack/Block)
    switch_to_player_1(&mut state);
    state.players[1].hand = vec![CardId::from(CARD_TRANQUILITY)];
    state.players[1].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1,
        &LegalAction::PlayCardPowered {
            hand_index: 0, card_id: CardId::from(CARD_TRANQUILITY),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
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

fn place_overload_in_center(state: &mut GameState, owner_idx: usize, color: ManaColor) {
    crate::skills::skills_interactive::place_skill_in_center(
        state,
        owner_idx,
        &SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        InteractiveSkillPayload::ManaOverload {
            marked_color: color,
        },
    );
}

fn push_mana_token(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(mk_types::state::ManaToken {
        color,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn enter_prowlers_combat(state: &mut GameState, player_idx: usize) {
    let tokens = [mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"))];
    crate::combat::execute_enter_combat(
        state,
        player_idx,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
}

#[test]
fn mana_overload_basic_fireball_triggers_and_preserves_fire_ranged_attack() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose Red (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    push_mana_token(&mut state, 1, ManaColor::Red);
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();

    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.ranged, 9, "basic Fireball (5) + Red Overload (4) = 9 Ranged");
    assert_eq!(atk.ranged_elements.fire, 9, "bonus must preserve Fire element");
    assert_eq!(atk.normal, 0, "bonus must not be added as Physical Melee");
    assert_eq!(atk.normal_elements.physical, 0);
    assert!(
        state.interactive_skill_center.is_empty(),
        "Red Overload must be consumed"
    );
}

#[test]
fn mana_overload_basic_fireball_outside_combat_does_not_consume() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Red);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    push_mana_token(&mut state, 1, ManaColor::Red);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[1].combat_accumulator.attack.ranged, 0);
    assert_eq!(state.players[1].combat_accumulator.attack.normal, 0);
    assert_eq!(
        state.interactive_skill_center.len(),
        1,
        "skipped out-of-combat Attack must not consume Mana Overload"
    );
}

#[test]
fn mana_overload_strong_spell_triggers_black_and_gold_still_ignored() {
    // 1. Red + Black strong Fireball triggers Black Overload -> 12 Siege Fire.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Black);
    switch_to_player_1(&mut state);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    push_mana_token(&mut state, 1, ManaColor::Red);
    push_mana_token(&mut state, 1, ManaColor::Black);
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();

    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.siege, 12, "powered Fireball (8) + Black Overload (4) = 12 Siege");
    assert_eq!(atk.siege_elements.fire, 12);
    assert_eq!(atk.normal, 0);
    assert!(state.interactive_skill_center.is_empty());

    // 2. Duplicate-hero safety: both Red and Black Overload eligible -> consumes first (Red) only.
    let (mut dup, mut dup_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut dup, 0, ManaColor::Red);
    // Add a synthetic third player owner so both placements are eligible for player 1.
    let mut p2 = dup.players[0].clone();
    p2.id = PlayerId::from("player_2");
    dup.players.push(p2);
    place_overload_in_center(&mut dup, 2, ManaColor::Black);
    switch_to_player_1(&mut dup);
    dup.time_of_day = TimeOfDay::Night;
    dup.source.dice.clear();
    dup.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    push_mana_token(&mut dup, 1, ManaColor::Red);
    push_mana_token(&mut dup, 1, ManaColor::Black);
    enter_prowlers_combat(&mut dup, 1);

    let epoch = dup.action_epoch;
    apply_legal_action(
        &mut dup,
        &mut dup_undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(dup.players[1].combat_accumulator.attack.siege, 12);
    assert_eq!(dup.interactive_skill_center.len(), 1);
    assert_eq!(
        dup.interactive_skill_center[0].payload,
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Black
        }
    );

    // 3. Gold + Black strong Fireball with only Red Overload does NOT trigger (Gold never matches).
    let (mut gold_state, mut gold_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut gold_state, 0, ManaColor::Red);
    switch_to_player_1(&mut gold_state);
    gold_state.time_of_day = TimeOfDay::Night;
    gold_state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: "allow_gold".into(),
        source: mk_types::modifier::ModifierSource::Site {
            site_type: "test".into(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::AllowGoldAtNight,
        },
        created_at_round: 1,
        created_by_player_id: gold_state.players[1].id.clone(),
    });
    gold_state.source.dice.clear();
    gold_state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    push_mana_token(&mut gold_state, 1, ManaColor::Gold);
    push_mana_token(&mut gold_state, 1, ManaColor::Black);
    enter_prowlers_combat(&mut gold_state, 1);

    let epoch = gold_state.action_epoch;
    apply_legal_action(
        &mut gold_state,
        &mut gold_undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(gold_state.players[1].combat_accumulator.attack.siege, 8);
    assert_eq!(gold_state.interactive_skill_center.len(), 1);
}

#[test]
fn mana_overload_choice_applies_only_to_chosen_branch_and_skips_heal() {
    // 1. Flame Wall (Fire Attack 5 vs Fire Block 7): choosing Fire Block gives 11 Fire Block,
    //    and Overload stays in center until the choice resolves.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Red);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_FLAME_WALL)];
    push_mana_token(&mut state, 1, ManaColor::Red);
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FLAME_WALL),
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.players[1].pending.has_active(),
        "Flame Wall should pause on Choice"
    );
    assert_eq!(
        state.interactive_skill_center.len(),
        1,
        "Overload must not be consumed before Choice resolves"
    );
    assert_eq!(state.players[1].combat_accumulator.attack.normal, 0);
    assert_eq!(state.players[1].combat_accumulator.block, 0);

    // Choose Fire Block 7 (index 1)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[1].combat_accumulator.block, 11);
    assert_eq!(state.players[1].combat_accumulator.block_elements.fire, 11);
    assert_eq!(state.players[1].combat_accumulator.attack.normal, 0);
    assert!(state.interactive_skill_center.is_empty());

    // Undo restores Flame Wall choice and Overload placement.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[1].combat_accumulator.block, 0);
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert!(state.players[1].pending.mana_overload.is_some());

    // 2. One With The Land powered (Move 4 | Heal 2 | TerrainBasedBlock): choosing Heal
    //    must NOT consume Green Overload.
    let (mut heal_state, mut heal_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut heal_state, 0, ManaColor::Green);
    switch_to_player_1(&mut heal_state);
    heal_state.source.dice.clear();
    heal_state.players[1].hand = vec![
        CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
        CardId::from(CARD_WOUND),
    ];
    push_mana_token(&mut heal_state, 1, ManaColor::Green);

    let epoch = heal_state.action_epoch;
    apply_legal_action(
        &mut heal_state,
        &mut heal_undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    // Outside combat with a wound in hand, TerrainBasedBlock is filtered out -> [Move 4, Heal 2].
    let epoch = heal_state.action_epoch;
    apply_legal_action(
        &mut heal_state,
        &mut heal_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();

    assert_eq!(heal_state.players[1].healing_points, 1, "1 wound healed + 1 overflow healing point");
    assert!(!heal_state.players[1].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert_eq!(heal_state.players[1].move_points, 0);
    assert_eq!(
        heal_state.interactive_skill_center.len(),
        1,
        "choosing Heal on a Choice card must not consume Mana Overload"
    );
}

#[test]
fn mana_overload_pure_magic_applies_to_chosen_type_and_ignores_secondary_mana() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Blue);
    let mut p2 = state.players[0].clone();
    p2.id = PlayerId::from("player_2");
    state.players.push(p2);
    place_overload_in_center(&mut state, 2, ManaColor::Red);

    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_PURE_MAGIC)];
    // One Blue token pays Pure Magic powered; second Blue + Red pay the secondary choice.
    push_mana_token(&mut state, 1, ManaColor::Blue);
    push_mana_token(&mut state, 1, ManaColor::Blue);
    push_mana_token(&mut state, 1, ManaColor::Red);
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    // Branch A: pick Blue (Block 7) -> 11 Physical Block, 0 Attack, Blue Overload consumed.
    let mut block_state = state.clone();
    let mut block_undo = undo.clone();
    let block_idx = match &block_state.players[1].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => c
            .options
            .iter()
            .position(|o| matches!(o, mk_types::effect::CardEffect::GainBlock { .. }))
            .expect("Blue Block option"),
        other => panic!("expected PureMagicConsume choice, got {other:?}"),
    };
    let epoch = block_state.action_epoch;
    apply_legal_action(
        &mut block_state,
        &mut block_undo,
        1,
        &LegalAction::ResolveChoice {
            choice_index: block_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(block_state.players[1].combat_accumulator.block, 11);
    assert_eq!(block_state.players[1].combat_accumulator.block_elements.physical, 11);
    assert_eq!(block_state.players[1].combat_accumulator.attack.normal, 0);
    assert_eq!(block_state.interactive_skill_center.len(), 1);
    assert_eq!(
        block_state.interactive_skill_center[0].payload,
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red
        },
        "Red Overload must remain untouched"
    );

    // Branch B: pick Red (Attack 7) -> 11 Melee Physical, outer Blue Overload consumed,
    // secondary Red mana must NOT consume Red Overload.
    let red_idx = match &state.players[1].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => c
            .options
            .iter()
            .position(|o| matches!(o, mk_types::effect::CardEffect::GainAttack { .. }))
            .expect("Red Attack option"),
        other => panic!("expected PureMagicConsume choice, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice {
            choice_index: red_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].combat_accumulator.attack.normal, 11);
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert_eq!(
        state.interactive_skill_center[0].payload,
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red
        },
        "secondary Red mana spend inside Pure Magic must not trigger Red Overload"
    );
}

#[test]
fn mana_overload_covers_all_special_effect_variants() {
    // 1. ManaBolt basic (Blue) + secondary White (Ranged Ice 6) with White Overload also present.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Blue);
    let mut p2 = state.players[0].clone();
    p2.id = PlayerId::from("player_2");
    state.players.push(p2);
    place_overload_in_center(&mut state, 2, ManaColor::White);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_MANA_BOLT)];
    push_mana_token(&mut state, 1, ManaColor::Blue);
    push_mana_token(&mut state, 1, ManaColor::White);
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
        },
        epoch,
    )
    .unwrap();
    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.ranged, 10, "ManaBolt White (6) + Blue Overload (4) = 10 Ranged Ice");
    assert_eq!(atk.ranged_elements.ice, 10);
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert_eq!(
        state.interactive_skill_center[0].payload,
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::White
        },
        "secondary White mana inside Mana Bolt must not trigger White Overload"
    );

    // 2. DiscardForBonus (Stout Resolve powered, Green).
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Green);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_STOUT_RESOLVE)];
    push_mana_token(&mut state, 1, ManaColor::Green);
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_STOUT_RESOLVE),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.interactive_skill_center.len(), 1);
    let block_choice_idx = match &state.players[1].pending.active {
        Some(mk_types::pending::ActivePending::DiscardForBonus(dfb)) => dfb
            .choice_options
            .iter()
            .position(|o| matches!(o, mk_types::effect::CardEffect::GainBlock { .. }))
            .expect("Block option in Stout Resolve"),
        other => panic!("expected DiscardForBonus, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveDiscardForBonus {
            choice_index: block_choice_idx,
            discard_count: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].combat_accumulator.block, 7, "Stout Resolve (3) + Overload (4) = 7");
    assert!(state.interactive_skill_center.is_empty());

    // 3. DiscardForAttack (Ritual Attack powered, Red; throws away White card -> Ranged Fire 4).
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Red);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_RITUAL_ATTACK), CardId::from(CARD_SONG_OF_WIND)];
    push_mana_token(&mut state, 1, ManaColor::Red);
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RITUAL_ATTACK),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.ranged, 8, "Ritual Attack powered White (4) + Overload (4) = 8 Ranged Fire");
    assert_eq!(atk.ranged_elements.fire, 8);
    assert_eq!(
        state.players[1].removed_cards,
        vec![CardId::from(CARD_SONG_OF_WIND)]
    );
    assert!(state.players[1].discard.is_empty());
    assert!(!state.players[1]
        .flags
        .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
    assert!(state.interactive_skill_center.is_empty());

    // 4. Sacrifice (Offering powered, Red + Black with Black Overload, Green+Red crystal pair -> Siege Fire 4).
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Black);
    switch_to_player_1(&mut state);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_OFFERING)];
    push_mana_token(&mut state, 1, ManaColor::Red);
    push_mana_token(&mut state, 1, ManaColor::Black);
    state.players[1].crystals.green = 1;
    state.players[1].crystals.red = 1;
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_OFFERING),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.siege, 8, "Offering Green+Red (4) + Black Overload (4) = 8 Siege Fire");
    assert_eq!(atk.siege_elements.fire, 8);
    assert!(state.interactive_skill_center.is_empty());

    // 5. SongOfWindPowered (White, with Blue mana pausing on SongOfWindLake).
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::White);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_SONG_OF_WIND)];
    push_mana_token(&mut state, 1, ManaColor::White);
    push_mana_token(&mut state, 1, ManaColor::Blue);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SONG_OF_WIND),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert_eq!(state.players[1].move_points, 2);
    // Decline lake payment (choice 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].move_points, 6, "Song of Wind powered (2) + Overload (4) = 6");
    assert!(state.interactive_skill_center.is_empty());

    // 6. PeacefulMomentAction (White, level-4 spent unit needs 8 influence -> 6 + 4 = 10 opens window).
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::White);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_PEACEFUL_MOMENT)];
    push_mana_token(&mut state, 1, ManaColor::White);
    let mut unit = make_unit("u_altem", UNIT_ALTEM_GUARDIANS, 4, false);
    unit.state = UnitState::Spent;
    state.players[1].units.push(unit);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PEACEFUL_MOMENT),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].influence_points, 10);
    assert!(
        state.players[1]
            .flags
            .contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING),
        "Peaceful Moment window must open when Overload pushes influence from 6 to 10 for level-4 unit"
    );
    assert!(state.interactive_skill_center.is_empty());
    // BeginPeacefulMomentHealing receives the full 10 Influence budget and can refresh the level-4 unit.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::BeginPeacefulMomentHealing,
        epoch,
    )
    .unwrap();
    let refresh_idx = match &state.players[1].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => match &c.resolution {
            mk_types::pending::ChoiceResolution::PeacefulMomentConversion {
                influence_remaining,
                option_map,
                ..
            } => {
                assert_eq!(*influence_remaining, 10);
                option_map
                    .iter()
                    .position(|o| {
                        matches!(o, mk_types::pending::PeacefulMomentOption::RefreshUnit { .. })
                    })
                    .expect("RefreshUnit option must be available with 10 influence")
            }
            other => panic!("expected PeacefulMomentConversion, got {other:?}"),
        },
        other => panic!("expected PeacefulMomentConversion choice, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice {
            choice_index: refresh_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].units[0].state, UnitState::Ready);

    // 7. Horn of Wrath powered Choice + Compound([GainAttack, RollDieForWound]) -> Mana Overload
    //    applies +4 once to the chosen Siege Physical attack.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Red);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    push_mana_token(&mut state, 1, ManaColor::Red);
    enter_prowlers_combat(&mut state, 1);
    let payment = mk_types::pending::CardManaPayment::Single(mk_types::pending::CardManaSource::Spend(
        mk_types::legal_action::ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Red,
            die_id: None,
        },
    ));
    let horn_powered = mk_data::cards::get_card(CARD_HORN_OF_WRATH)
        .unwrap()
        .powered_effect;
    crate::card_play::resolve_paid_card_with_continuation(
        &mut state,
        1,
        crate::card_play::PaidCardCast {
            card_id: CardId::from(CARD_HORN_OF_WRATH),
            mode: mk_types::pending::EffectMode::Powered,
            effect: horn_powered,
            payment: Some(&payment),
            target_color: None,
        },
        Vec::new(),
        Some(&mut undo),
    );
    // Option 3 = +3 (Siege Physical 8 + RollDieForWound(3))
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 3 },
        epoch,
    )
    .unwrap();
    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.siege, 12);
    assert_eq!(atk.siege_elements.physical, 12);
    assert!(state.interactive_skill_center.is_empty());

    // 8. TerrainBasedBlock (One With The Land powered, Green, Day = Fire Block on Plains cost 2).
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Green);
    switch_to_player_1(&mut state);
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)];
    push_mana_token(&mut state, 1, ManaColor::Green);
    let pos = state.players[1].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().terrain = Terrain::Plains;
    enter_prowlers_combat(&mut state, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    // In combat without wounds, Move and Heal are filtered out -> TerrainBasedBlock auto-resolves.
    assert!(state.players[1].pending.active.is_none());
    assert_eq!(state.players[1].combat_accumulator.block, 6, "Plains cost (2) + Overload (4) = 6 Fire Block");
    assert_eq!(state.players[1].combat_accumulator.block_elements.fire, 6);
    assert!(state.interactive_skill_center.is_empty());

    // 9. GainAttackBowResolved (BowAttackTransformation active during RangedSiege).
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Red);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    push_mana_token(&mut state, 1, ManaColor::Red);
    enter_prowlers_combat(&mut state, 1);
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: "bow_transform".into(),
        source: mk_types::modifier::ModifierSource::Site {
            site_type: "test".into(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::BowAttackTransformation,
        created_at_round: 1,
        created_by_player_id: state.players[1].id.clone(),
    });

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();
    // Choose Siege (index 1: 5 Siege Fire)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.siege, 9, "bow-resolved Siege Fire (5) + Overload (4) = 9");
    assert_eq!(atk.siege_elements.fire, 9);
    assert_eq!(atk.ranged, 0);
    assert!(state.interactive_skill_center.is_empty());
}

#[test]
fn mana_overload_respects_attack_modifiers_and_compound_target_choice() {
    // 1. TransformAttacksColdFire + AddSiegeToAttacks both apply to the +4 bonus.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut state, 0, ManaColor::Red);
    switch_to_player_1(&mut state);
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    push_mana_token(&mut state, 1, ManaColor::Red);
    enter_prowlers_combat(&mut state, 1);
    for (id, effect) in [
        ("coldfire", mk_types::modifier::ModifierEffect::TransformAttacksColdFire),
        ("add_siege", mk_types::modifier::ModifierEffect::AddSiegeToAttacks),
    ] {
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: id.into(),
            source: mk_types::modifier::ModifierSource::Site {
                site_type: "test".into(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect,
            created_at_round: 1,
            created_by_player_id: state.players[1].id.clone(),
        });
    }

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();
    let atk = &state.players[1].combat_accumulator.attack;
    assert_eq!(atk.ranged, 0);
    assert_eq!(atk.ranged_elements.cold_fire, 0);
    assert_eq!(atk.ranged_elements.fire, 0);
    assert_eq!(atk.siege, 9);
    assert_eq!(atk.siege_elements.cold_fire, 9);
    assert!(state.interactive_skill_center.is_empty());

    // 2. Compound Move 4 + Block 4 OUTSIDE combat: Block is skipped, auto-applies +4 Move (8 total).
    let drain_move_block_with_overload = |state: &mut GameState, undo: &mut UndoStack| {
        undo.save(state);
        state.action_epoch += 1;
        state.players[1].pending.mana_overload = Some(mk_types::pending::PendingManaOverload {
            marked_color: ManaColor::White,
            source_card_id: Some(CardId::from(CARD_MARCH)),
            targets: Vec::new(),
            outer_continuation: Vec::new(),
        });
        crate::effect_queue::continuation::run_continuation(
            state,
            1,
            vec![mk_types::pending::ContinuationEntry {
                effect: mk_types::effect::CardEffect::Compound {
                    effects: vec![
                        mk_types::effect::CardEffect::GainMove { amount: 4 },
                        mk_types::effect::CardEffect::GainBlock {
                            amount: 4,
                            element: Element::Physical,
                        },
                    ],
                },
                source_card_id: Some(CardId::from(CARD_MARCH)),
            }],
            crate::effect_queue::continuation::PendingChoiceAttribution::card(CardId::from(
                CARD_MARCH,
            )),
            Some(undo),
        );
    };

    let (mut outside, mut outside_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut outside, 0, ManaColor::White);
    switch_to_player_1(&mut outside);
    outside.source.dice.clear();
    drain_move_block_with_overload(&mut outside, &mut outside_undo);
    assert!(outside.players[1].pending.active.is_none());
    assert_eq!(outside.players[1].move_points, 8);
    assert_eq!(outside.players[1].combat_accumulator.block, 0);
    assert!(outside.interactive_skill_center.is_empty());

    // 3. Compound Move 4 + Block 4 INSIDE combat: presents ManaOverloadBonusSelect (Move vs Block).
    let (mut inside, mut inside_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut inside, 0, ManaColor::White);
    switch_to_player_1(&mut inside);
    inside.source.dice.clear();
    enter_prowlers_combat(&mut inside, 1);
    drain_move_block_with_overload(&mut inside, &mut inside_undo);
    assert_eq!(inside.players[1].move_points, 4);
    assert_eq!(inside.players[1].combat_accumulator.block, 4);
    assert_eq!(inside.interactive_skill_center.len(), 1);
    match &inside.players[1].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => {
            assert!(matches!(
                c.resolution,
                mk_types::pending::ChoiceResolution::ManaOverloadBonusSelect {
                    marked_color: ManaColor::White,
                    ..
                }
            ));
            assert_eq!(c.options.len(), 2);
        }
        other => panic!("expected ManaOverloadBonusSelect, got {other:?}"),
    }
    let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&inside, 1, &inside_undo);
    assert!(
        legal
            .actions
            .contains(&LegalAction::ResolveChoice { choice_index: 0 }),
        "Move +4 option must be enumerated in RangedSiege"
    );
    assert!(
        legal
            .actions
            .contains(&LegalAction::ResolveChoice { choice_index: 1 }),
        "Block +4 option must not be pruned by domination in RangedSiege"
    );
    let client = crate::client_state::to_client_state(&inside, &inside.players[1].id);
    assert_eq!(client.players[1].pending.as_ref().unwrap().options.len(), 2);

    // Cloned branch: pick Move (index 0) -> 8 Move, 4 Physical Block, Overload consumed.
    let mut move_branch = inside.clone();
    let mut move_undo = inside_undo.clone();
    let move_epoch = move_branch.action_epoch;
    apply_legal_action(
        &mut move_branch,
        &mut move_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        move_epoch,
    )
    .unwrap();
    assert_eq!(move_branch.players[1].move_points, 8);
    assert_eq!(move_branch.players[1].combat_accumulator.block, 4);
    assert!(move_branch.interactive_skill_center.is_empty());

    // Pick Block (index 1) -> 4 Move, 8 Physical Block, Overload consumed.
    let epoch = inside.action_epoch;
    apply_legal_action(
        &mut inside,
        &mut inside_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(inside.players[1].move_points, 4);
    assert_eq!(inside.players[1].combat_accumulator.block, 8);
    assert_eq!(inside.players[1].combat_accumulator.block_elements.physical, 8);
    assert!(inside.interactive_skill_center.is_empty());

    // Serde round-trip check when ManaOverloadBonusSelect is active.
    let epoch = inside.action_epoch;
    apply_legal_action(&mut inside, &mut inside_undo, 1, &LegalAction::Undo, epoch).unwrap();
    let json = serde_json::to_string(&inside).unwrap();
    let restored: GameState = serde_json::from_str(&json).unwrap();
    assert!(restored.players[1].pending.mana_overload.is_none());
    match &restored.players[1].pending.active {
        Some(mk_types::pending::ActivePending::Choice(c)) => match &c.resolution {
            mk_types::pending::ChoiceResolution::ManaOverloadBonusSelect {
                marked_color,
                targets,
            } => {
                assert_eq!(*marked_color, ManaColor::White);
                assert_eq!(
                    targets,
                    &[
                        mk_types::pending::ManaOverloadTarget::Move,
                        mk_types::pending::ManaOverloadTarget::Block {
                            element: Element::Physical,
                        },
                    ]
                );
            }
            other => panic!("expected ManaOverloadBonusSelect, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    }
}

#[test]
fn mana_overload_solo_next_turn_undo_and_outer_continuation_isolation() {
    // 1. Solo next-turn window triggers on basic Fireball and Undo restores center placement.
    let (mut solo, mut solo_undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    solo.source.dice.clear();
    solo.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_FIREBALL)];
    solo.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    activate_skill(&mut solo, &mut solo_undo, SKILL_TOVAK_MANA_OVERLOAD);
    // Choose Red (index 0) — also grants Red token.
    let epoch = solo.action_epoch;
    apply_legal_action(
        &mut solo,
        &mut solo_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = solo.action_epoch;
    apply_legal_action(
        &mut solo,
        &mut solo_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    let epoch = solo.action_epoch;
    apply_legal_action(&mut solo, &mut solo_undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(solo.turn_number, 1);
    push_mana_token(&mut solo, 0, ManaColor::Red);
    let fb_idx = solo.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_FIREBALL)
        .expect("Fireball in hand");
    enter_prowlers_combat(&mut solo, 0);

    let epoch = solo.action_epoch;
    apply_legal_action(
        &mut solo,
        &mut solo_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: fb_idx,
            card_id: CardId::from(CARD_FIREBALL),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(solo.players[0].combat_accumulator.attack.ranged, 9);
    assert_eq!(solo.players[0].combat_accumulator.attack.ranged_elements.fire, 9);
    assert!(solo.interactive_skill_center.is_empty());

    let epoch = solo.action_epoch;
    apply_legal_action(&mut solo, &mut solo_undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(solo.players[0].combat_accumulator.attack.ranged, 0);
    assert_eq!(solo.interactive_skill_center.len(), 1);
    assert_eq!(
        solo.interactive_skill_center[0].payload,
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red
        }
    );

    // 2. Outer continuation behind Tranquility powered (Green, Heal) must NOT consume Green Overload.
    let (mut cont_state, mut cont_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut cont_state, 0, ManaColor::Green);
    switch_to_player_1(&mut cont_state);
    cont_state.source.dice.clear();
    cont_state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    cont_state.players[1].deck = vec![CardId::from(CARD_MARCH); 2];
    push_mana_token(&mut cont_state, 1, ManaColor::Green);
    let payment = mk_types::pending::CardManaPayment::Single(mk_types::pending::CardManaSource::Spend(
        mk_types::legal_action::ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Green,
            die_id: None,
        },
    ));
    let tranq = mk_data::cards::get_card(CARD_TRANQUILITY).unwrap();
    crate::card_play::resolve_paid_card_with_continuation(
        &mut cont_state,
        1,
        crate::card_play::PaidCardCast {
            card_id: CardId::from(CARD_TRANQUILITY),
            mode: mk_types::pending::EffectMode::Powered,
            effect: tranq.powered_effect.clone(),
            payment: Some(&payment),
            target_color: None,
        },
        vec![mk_types::pending::ContinuationEntry {
            effect: mk_types::effect::CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
        }],
        Some(&mut cont_undo),
    );
    assert!(cont_state.players[1].pending.has_active(), "Tranquility pauses on Heal vs Draw choice");
    let epoch = cont_state.action_epoch;
    apply_legal_action(
        &mut cont_state,
        &mut cont_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(cont_state.players[1].healing_points, 1, "1 wound healed + 1 overflow healing point");
    assert_eq!(cont_state.players[1].move_points, 2, "outer continuation must still run without +4");
    assert_eq!(cont_state.interactive_skill_center.len(), 1);
    assert!(cont_state.players[1].pending.mana_overload.is_none());

    // 3. Outer continuation behind Fireball basic (Red) must NOT enter ManaOverloadBonusSelect.
    let (mut fb_cont, mut fb_cont_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut fb_cont, 0, ManaColor::Red);
    switch_to_player_1(&mut fb_cont);
    fb_cont.source.dice.clear();
    push_mana_token(&mut fb_cont, 1, ManaColor::Red);
    enter_prowlers_combat(&mut fb_cont, 1);
    let red_payment = mk_types::pending::CardManaPayment::Single(
        mk_types::pending::CardManaSource::Spend(mk_types::legal_action::ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Red,
            die_id: None,
        }),
    );
    let fireball = mk_data::cards::get_card(CARD_FIREBALL).unwrap();
    crate::card_play::resolve_paid_card_with_continuation(
        &mut fb_cont,
        1,
        crate::card_play::PaidCardCast {
            card_id: CardId::from(CARD_FIREBALL),
            mode: mk_types::pending::EffectMode::Basic,
            effect: fireball.basic_effect.clone(),
            payment: Some(&red_payment),
            target_color: None,
        },
        vec![mk_types::pending::ContinuationEntry {
            effect: mk_types::effect::CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
        }],
        Some(&mut fb_cont_undo),
    );
    assert!(fb_cont.players[1].pending.active.is_none());
    assert_eq!(fb_cont.players[1].combat_accumulator.attack.ranged, 9);
    assert_eq!(fb_cont.players[1].combat_accumulator.attack.ranged_elements.fire, 9);
    assert_eq!(fb_cont.players[1].move_points, 2, "outer GainMove must not receive Overload bonus");
    assert!(fb_cont.interactive_skill_center.is_empty());
    assert!(fb_cont.players[1].pending.mana_overload.is_none());

    // 4. Stout Resolve powered (DiscardForBonus) with outer GainMove(2) finalizes cleanly.
    let (mut dfb_cont, mut dfb_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut dfb_cont, 0, ManaColor::Green);
    switch_to_player_1(&mut dfb_cont);
    dfb_cont.source.dice.clear();
    push_mana_token(&mut dfb_cont, 1, ManaColor::Green);
    enter_prowlers_combat(&mut dfb_cont, 1);
    let green_payment = mk_types::pending::CardManaPayment::Single(
        mk_types::pending::CardManaSource::Spend(mk_types::legal_action::ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Green,
            die_id: None,
        }),
    );
    let stout = mk_data::cards::get_card(CARD_STOUT_RESOLVE).unwrap();
    crate::card_play::resolve_paid_card_with_continuation(
        &mut dfb_cont,
        1,
        crate::card_play::PaidCardCast {
            card_id: CardId::from(CARD_STOUT_RESOLVE),
            mode: mk_types::pending::EffectMode::Powered,
            effect: stout.powered_effect.clone(),
            payment: Some(&green_payment),
            target_color: None,
        },
        vec![mk_types::pending::ContinuationEntry {
            effect: mk_types::effect::CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
        }],
        Some(&mut dfb_undo),
    );
    let block_choice_idx = match &dfb_cont.players[1].pending.active {
        Some(mk_types::pending::ActivePending::DiscardForBonus(dfb)) => dfb
            .choice_options
            .iter()
            .position(|o| matches!(o, mk_types::effect::CardEffect::GainBlock { .. }))
            .expect("Block option in Stout Resolve"),
        other => panic!("expected DiscardForBonus, got {other:?}"),
    };
    let epoch = dfb_cont.action_epoch;
    apply_legal_action(
        &mut dfb_cont,
        &mut dfb_undo,
        1,
        &LegalAction::ResolveDiscardForBonus {
            choice_index: block_choice_idx,
            discard_count: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(dfb_cont.players[1].combat_accumulator.block, 7);
    assert_eq!(dfb_cont.players[1].move_points, 2);
    assert!(dfb_cont.interactive_skill_center.is_empty());
    assert!(dfb_cont.players[1].pending.mana_overload.is_none());
}

#[test]
fn mana_overload_possess_enemy_and_resume_continuation_spells_finalize_cleanly() {
    // 1. Multi-enemy PossessEnemy (Charm powered, White) applies +4 Melee Attack
    //    and finalizes via resume_continuation.
    let (mut charm_state, mut charm_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut charm_state, 0, ManaColor::White);
    switch_to_player_1(&mut charm_state);
    charm_state.source.dice.clear();
    charm_state.players[1].hand = vec![CardId::from(CARD_CHARM)];
    push_mana_token(&mut charm_state, 1, ManaColor::White);
    push_mana_token(&mut charm_state, 1, ManaColor::Black);
    charm_state.time_of_day = TimeOfDay::Night;
    let tokens = [
        mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
        mk_types::ids::EnemyTokenId::from(format!("{ENEMY_DIGGERS}_1")),
    ];
    crate::combat::execute_enter_combat(
        &mut charm_state,
        1,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let epoch = charm_state.action_epoch;
    apply_legal_action(
        &mut charm_state,
        &mut charm_undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CHARM),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    // Choose Prowlers (index 0: attack 4 Physical) in RangedSiege -> Overload consumed,
    // deferred until Attack phase where 4 + 4 = 8 Physical Melee is granted.
    let epoch = charm_state.action_epoch;
    apply_legal_action(
        &mut charm_state,
        &mut charm_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(charm_state.players[1].combat_accumulator.attack.normal, 0);
    assert!(charm_state.interactive_skill_center.is_empty());
    assert!(charm_state.players[1].pending.mana_overload.is_none());

    // Advance RangedSiege -> Block -> AssignDamage -> Attack.
    while charm_state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        let epoch = charm_state.action_epoch;
        apply_legal_action(
            &mut charm_state,
            &mut charm_undo,
            1,
            &LegalAction::EndCombatPhase,
            epoch,
        )
        .unwrap();
    }
    let atk = &charm_state.players[1].combat_accumulator.attack;
    assert_eq!(atk.normal, 8, "PossessEnemy Prowlers (4) + White Overload (4) = 8 Melee");
    assert_eq!(atk.normal_elements.physical, 8);

    // 1b. Casting Charm powered directly in Attack phase applies +4 immediately.
    let (mut charm_atk_state, mut charm_atk_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut charm_atk_state, 0, ManaColor::White);
    switch_to_player_1(&mut charm_atk_state);
    charm_atk_state.source.dice.clear();
    charm_atk_state.players[1].hand = vec![CardId::from(CARD_CHARM)];
    push_mana_token(&mut charm_atk_state, 1, ManaColor::White);
    push_mana_token(&mut charm_atk_state, 1, ManaColor::Black);
    charm_atk_state.time_of_day = TimeOfDay::Night;
    let tokens = [
        mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
        mk_types::ids::EnemyTokenId::from(format!("{ENEMY_DIGGERS}_1")),
    ];
    crate::combat::execute_enter_combat(
        &mut charm_atk_state,
        1,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    charm_atk_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = charm_atk_state.action_epoch;
    apply_legal_action(
        &mut charm_atk_state,
        &mut charm_atk_undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CHARM),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    let epoch = charm_atk_state.action_epoch;
    apply_legal_action(
        &mut charm_atk_state,
        &mut charm_atk_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let atk = &charm_atk_state.players[1].combat_accumulator.attack;
    assert_eq!(atk.normal, 8, "Attack-phase PossessEnemy (4) + White Overload (4) = 8 Melee");
    assert_eq!(atk.normal_elements.physical, 8);
    assert!(charm_atk_state.interactive_skill_center.is_empty());
    assert!(charm_atk_state.players[1].pending.mana_overload.is_none());

    // 2. Mind Read (White spell with resume_continuation) must clear pending.mana_overload
    //    so a subsequent March basic does not steal White Overload.
    let (mut mr_state, mut mr_undo) =
        setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    place_overload_in_center(&mut mr_state, 0, ManaColor::White);
    switch_to_player_1(&mut mr_state);
    mr_state.source.dice.clear();
    mr_state.players[1].hand = vec![CardId::from(CARD_MIND_READ), CardId::from(CARD_MARCH)];
    push_mana_token(&mut mr_state, 1, ManaColor::White);
    let epoch = mr_state.action_epoch;
    apply_legal_action(
        &mut mr_state,
        &mut mr_undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
        },
        epoch,
    )
    .unwrap();
    assert!(mr_state.players[1].pending.has_active());
    let epoch = mr_state.action_epoch;
    apply_legal_action(
        &mut mr_state,
        &mut mr_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(
        mr_state.players[1].pending.mana_overload.is_none(),
        "resume_continuation must finalize and clear pending.mana_overload even with empty continuation"
    );
    assert_eq!(mr_state.interactive_skill_center.len(), 1);

    let epoch = mr_state.action_epoch;
    apply_legal_action(
        &mut mr_state,
        &mut mr_undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(mr_state.players[1].move_points, 2, "March must not steal leaked Mana Overload");
    assert_eq!(mr_state.interactive_skill_center.len(), 1);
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
    const DIE_0: &str = "die_0";
    const DIE_1: &str = "die_1";
    const PLAYER_1: &str = "player_1";

    // If Goldyx is at max crystals for the chosen die color, crystal stays capped at 3
    // and overflows into a mana token.
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    state.players[0].crystals.red = 3;
    state.source.dice = vec![
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_0),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_1),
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

    // Player 1 uses 2 dice of distinct basic colors: die_0 (Blue) + die_1 (Red).
    state.players[1].used_die_ids.push(mk_types::ids::SourceDieId::from(DIE_0));
    state.players[1].used_die_ids.push(mk_types::ids::SourceDieId::from(DIE_1));
    state.source.dice[0].taken_by_player_id = Some(mk_types::ids::PlayerId::from(PLAYER_1));
    state.source.dice[1].taken_by_player_id = Some(mk_types::ids::PlayerId::from(PLAYER_1));

    let paused = crate::end_turn::check_source_opening_crystal(&mut state, 1);
    assert!(paused);
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { ref options, .. })
            if options.len() == 2 && options[1].color == BasicManaColor::Red
    ));

    // Choose Red (index 1): Goldyx's Red crystals stay capped at 3 and overflow to a Red token.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].crystals.red, 3);
    assert!(state.players[0]
        .pure_mana
        .iter()
        .any(|t| t.color == ManaColor::Red));
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));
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
        state.players[1].position = Some(HexCoord::new(1, 0));
        if let Some(hex) = state.map.hexes.get_mut(&pos.key()) {
            hex.site = Some(Site {
                site_type: SiteType::Village,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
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

#[test]
fn master_of_chaos_level_up_drawn_pair_does_not_grant_next_turn_free_rotate() {
    let mut state = create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
    state.players[0].remaining_hero_skills = vec![
        SkillId::from(SKILL_KRANG_CURSE),
        SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS),
    ];
    let mut undo = UndoStack::new();

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::LevelUpRewards);

    let moc_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::LevelUpReward(reward)) => reward
            .drawn_skills
            .iter()
            .position(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
            .expect("Master of Chaos should be in drawn pair"),
        other => panic!("Expected LevelUpReward pending, got {:?}", other),
    };
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ChooseLevelUpSkill {
                skill_index,
                from_common_pool: false,
            } if *skill_index == moc_idx
        )
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });

    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(
        state.players[0]
            .skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
    );
    let moc = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos wheel state should be initialized");
    assert!(
        !moc.free_rotate_available,
        "Master of Chaos acquired during LevelUpRewards must not grant free_rotate_available on the immediately following turn"
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::RotateMasterOfChaosFree),
        "RotateMasterOfChaosFree must not be offered immediately after acquiring Master of Chaos via LevelUpRewards"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS),
        "Turn reset must clear the temporary used_this_turn marker after LevelUpRewards"
    );
}

#[test]
fn master_of_chaos_level_up_common_pool_does_not_grant_next_turn_free_rotate() {
    let mut state = create_solo_game(42, Hero::Goldyx);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)];
    let mut undo = UndoStack::new();

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::LevelUpRewards);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: true,
            }
        )
    });

    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(
        state.players[0]
            .skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
    );
    let moc = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos wheel state should be initialized");
    assert!(
        !moc.free_rotate_available,
        "Master of Chaos acquired from common pool during LevelUpRewards must not grant free_rotate_available next turn"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS
    )));
}

#[test]
fn master_of_chaos_multi_level_up_does_not_grant_next_turn_free_rotate() {
    let mut state = create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[3] as i32;
    state.players[0].remaining_hero_skills = vec![
        SkillId::from(SKILL_KRANG_CURSE),
        SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS),
        SkillId::from(SKILL_KRANG_SPIRIT_GUIDES),
        SkillId::from(SKILL_KRANG_BATTLE_HARDENED),
    ];
    let mut undo = UndoStack::new();

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::LevelUpRewards);

    // Pick Master of Chaos during whichever reward offers it (Level 2 or Level 4).
    let mut picked_moc_on_level = None;
    while state.players[0].end_turn_step == EndTurnStage::LevelUpRewards {
        let (level, drawn_skills) = match state.players[0].pending.active.as_ref() {
            Some(ActivePending::LevelUpReward(reward)) => {
                (reward.level, reward.drawn_skills.clone())
            }
            other => panic!("Expected LevelUpReward pending, got {:?}", other),
        };
        let skill_index = if let Some(idx) = drawn_skills
            .iter()
            .position(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
        {
            picked_moc_on_level = Some(level);
            idx
        } else {
            0
        };
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(
                a,
                LegalAction::ChooseLevelUpSkill {
                    skill_index: idx,
                    from_common_pool: false,
                } if *idx == skill_index
            )
        });
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
        });
        if picked_moc_on_level == Some(level)
            && state.players[0].end_turn_step == EndTurnStage::LevelUpRewards
        {
            assert!(
                state.players[0]
                    .skill_cooldowns
                    .used_this_turn
                    .iter()
                    .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS),
                "used_this_turn marker must persist until the remaining LevelUpRewards finish"
            );
        }
    }

    assert_eq!(
        picked_moc_on_level,
        Some(2),
        "Seed 42 should exercise Master of Chaos picked on Level 2 before the Level 4 reward"
    );
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    let moc = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos wheel state should be initialized");
    assert!(
        !moc.free_rotate_available,
        "Master of Chaos acquired during a multi-level-up must not grant free_rotate_available next turn"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
}

#[test]
fn master_of_chaos_level_up_with_time_bending_does_not_grant_extra_turn_free_rotate() {
    use mk_data::cards::CARD_SPACE_BENDING;
    use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
    use mk_types::ids::ModifierId;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        RuleOverride,
    };

    const MOD_TIME_BENDING: &str = "mod_test_time_bending";

    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Krang, Hero::Goldyx],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    let p0_id = state.players[0].id.clone();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
    state.players[0].remaining_hero_skills = vec![
        SkillId::from(SKILL_KRANG_CURSE),
        SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS),
    ];
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TIME_BENDING),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SPACE_BENDING),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::TimeBendingActive,
        },
        created_at_round: state.round,
        created_by_player_id: p0_id,
    });
    let mut undo = UndoStack::new();

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::LevelUpRewards);

    let moc_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::LevelUpReward(reward)) => reward
            .drawn_skills
            .iter()
            .position(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
            .expect("Master of Chaos should be in drawn pair"),
        other => panic!("Expected LevelUpReward pending, got {:?}", other),
    };
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ChooseLevelUpSkill {
                skill_index,
                from_common_pool: false,
            } if *skill_index == moc_idx
        )
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });

    assert_eq!(
        state.current_player_index, 0,
        "Time Bending should grant Krang an immediate extra turn"
    );
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive
            }
        )),
        "Time Bending modifier should be consumed on transition to the extra turn"
    );
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    let moc = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos wheel state should be initialized");
    assert!(
        !moc.free_rotate_available,
        "Master of Chaos acquired during LevelUpRewards must not grant free_rotate_available on the Time Bending extra turn"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS
    )));
}

#[test]
fn master_of_chaos_level_up_grants_free_rotate_on_turn_n_plus_2() {
    let mut state = create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
    state.players[0].remaining_hero_skills = vec![
        SkillId::from(SKILL_KRANG_CURSE),
        SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS),
    ];
    let mut undo = UndoStack::new();

    // Turn 1: cross Level 2 and pick Master of Chaos during LevelUpRewards.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    let moc_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::LevelUpReward(reward)) => reward
            .drawn_skills
            .iter()
            .position(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS)
            .expect("Master of Chaos should be in drawn pair"),
        other => panic!("Expected LevelUpReward pending, got {:?}", other),
    };
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ChooseLevelUpSkill {
                skill_index,
                from_common_pool: false,
            } if *skill_index == moc_idx
        )
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });

    // Turn 2: no free rotate yet, but skill is usable (used_this_turn was cleared).
    assert!(
        !state.players[0]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available
    );
    let turn_2_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!turn_2_legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
    assert!(turn_2_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS
    )));

    // End Turn 2 without using Master of Chaos.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    // Turn 3 (N+2): free rotate window must now open.
    assert!(
        state.players[0]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available,
        "After owning Master of Chaos for a full turn without using it, Turn N+2 must grant free_rotate_available"
    );
    let turn_3_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        turn_3_legal.actions.contains(&LegalAction::RotateMasterOfChaosFree),
        "RotateMasterOfChaosFree must be offered at start of Turn N+2"
    );
}

#[test]
fn master_of_chaos_circlet_powered_remains_usable_same_turn() {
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
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS),
        "Mid-turn Circlet acquisition must not mark Master of Chaos in used_this_turn"
    );
    let initial_pos = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos wheel state should be initialized")
        .position;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS
        )),
        "Master of Chaos acquired via powered Circlet must remain usable this turn"
    );

    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    assert_eq!(
        state.players[0].master_of_chaos_state.as_ref().unwrap().position,
        rotate_clockwise(initial_pos)
    );
}

#[test]
fn master_of_chaos_higher_level_start_does_not_mark_used_or_grant_free_rotate() {
    use mk_data::scenarios::{
        apply_higher_level_variant, full_conquest_2p, SCENARIO_FULL_CONQUEST_2P,
    };

    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Krang],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    crate::setup::place_initial_tiles(&mut state);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)];
    let mut undo = UndoStack::new();

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: true,
            }
        )
    });

    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    let moc = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos wheel state should be initialized");
    assert!(!moc.free_rotate_available);
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MASTER_OF_CHAOS),
        "Higher-Level Start acquisition during TacticsSelection must not mark Master of Chaos in used_this_turn"
    );
}

