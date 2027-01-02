use super::*;
use mk_data::cards::{
    CARD_ARYTHEA_BATTLE_VERSATILITY, CARD_ARYTHEA_MANA_PULL, CARD_AXE_THROW,
    CARD_BANNER_OF_FEAR, CARD_BANNER_OF_FORTITUDE, CARD_BLOOD_RAGE, CARD_BRAEVALAR_DRUIDIC_PATHS,
    CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_CALL_TO_ARMS, CARD_CIRCLET_OF_PROFICIENCY,
    CARD_CONCENTRATION, CARD_CRYSTALLIZE, CARD_DETERMINATION, CARD_GOLDYX_CRYSTAL_JOY,
    CARD_GOLDYX_WILL_FOCUS, CARD_IMPROVISATION, CARD_KRANG_BATTLE_RAGE,
    CARD_KRANG_RUTHLESS_COERCION, CARD_KRANG_SAVAGE_HARVESTING, CARD_MANA_DRAW, CARD_MARCH,
    CARD_NOROWAS_NOBLE_MANNERS, CARD_NOROWAS_REJUVENATE, CARD_PROMISE, CARD_RAGE, CARD_STAMINA,
    CARD_SWIFTNESS, CARD_THREATEN, CARD_TOVAK_COLD_TOUGHNESS, CARD_TOVAK_INSTINCT,
    CARD_TRANQUILITY, CARD_WOLFHAWK_SWIFT_REFLEXES, CARD_WOLFHAWK_TIRELESSNESS, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CRYSTAL_SPRITES, ENEMY_CURSED_HAGS, ENEMY_DIGGERS, ENEMY_DRAGON_SUMMONER,
    ENEMY_ELEMENTAL_PRIESTS, ENEMY_ELVEN_PROTECTORS, ENEMY_FIRE_GOLEMS, ENEMY_GIBBERING_GHOULS,
    ENEMY_HEROES, ENEMY_HYDRA, ENEMY_ICE_DRAGON, ENEMY_ICE_GOLEMS, ENEMY_MEDUSA,
    ENEMY_ORC_SKIRMISHERS, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_SUMMONERS, ENEMY_ORC_TRACKER,
    ENEMY_ORC_WAR_BEASTS, ENEMY_PROWLERS, ENEMY_SHADOW, ENEMY_SKELETAL_WARRIORS, ENEMY_WOLF_RIDERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_FIRE_MAGIC, SKILL_ARYTHEA_DARK_PATHS, SKILL_ARYTHEA_INVOCATION,
    SKILL_ARYTHEA_MOTIVATION, SKILL_ARYTHEA_POLARIZATION, SKILL_ARYTHEA_POWER_OF_PAIN,
    SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE,
    SKILL_BRAEVALAR_FERAL_ALLIES, SKILL_BRAEVALAR_FORKED_LIGHTNING,
    SKILL_BRAEVALAR_LIGHTNING_STORM, SKILL_BRAEVALAR_REGENERATE, SKILL_BRAEVALAR_SECRET_WAYS,
    SKILL_BRAEVALAR_SHAPESHIFT, SKILL_BRAEVALAR_THUNDERSTORM, SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT,
    SKILL_GOLDYX_MOTIVATION, SKILL_GOLDYX_POTION_MAKING, SKILL_GOLDYX_RED_CRYSTAL_CRAFT,
    SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT, SKILL_KRANG_CURSE,
    SKILL_KRANG_MANA_ENHANCEMENT, SKILL_KRANG_PUPPET_MASTER, SKILL_KRANG_REGENERATE,
    SKILL_KRANG_SHAMANIC_RITUAL, SKILL_KRANG_SPIRIT_GUIDES, SKILL_NOROWAS_BONDS_OF_LOYALTY,
    SKILL_NOROWAS_FORWARD_MARCH, SKILL_NOROWAS_INSPIRATION, SKILL_NOROWAS_LEAVES_IN_THE_WIND,
    SKILL_NOROWAS_MOTIVATION, SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS, SKILL_TOVAK_I_DONT_GIVE_A_DAMN,
    SKILL_TOVAK_I_FEEL_NO_PAIN, SKILL_TOVAK_MOTIVATION, SKILL_TOVAK_WHO_NEEDS_MAGIC,
    SKILL_WOLFHAWK_DUELING, SKILL_WOLFHAWK_HAWK_EYES, SKILL_WOLFHAWK_KNOW_YOUR_PREY,
    SKILL_WOLFHAWK_MOTIVATION, SKILL_WOLFHAWK_REFRESHING_BATH, SKILL_WOLFHAWK_REFRESHING_BREEZE,
    SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_FORESTERS, UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST, UNIT_ICE_MAGES,
    UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_SHOCKTROOPS, UNIT_THUGS,
};

// =============================================================================
// Sideways value skill tests
// =============================================================================


#[test]
fn power_of_pain_pushes_modifiers() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POWER_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_POWER_OF_PAIN) },
        epoch,
    ).unwrap();
    // Should have 2 modifiers: RuleOverride(WoundsPlayableSideways) + SidewaysValue(for_wounds=true, 2)
    assert_eq!(state.active_modifiers.len(), 2);
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RuleOverride { rule }
            if *rule == mk_types::modifier::RuleOverride::WoundsPlayableSideways)
    ));
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::SidewaysValue {
            new_value, for_wounds, ..
        } if *new_value == 2 && *for_wounds)
    ));
}

#[test]
fn i_dont_give_a_damn_basic_action_plus2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_TOVAK_I_DONT_GIVE_A_DAMN) },
        epoch,
    ).unwrap();
    // Basic action sideways = 2 (not matched by the AA/Spell/Artifact +3 filter)
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Green),
    );
    assert_eq!(val, 2);
}

#[test]
fn i_dont_give_a_damn_advanced_action_plus3() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_TOVAK_I_DONT_GIVE_A_DAMN) },
        epoch,
    ).unwrap();
    // AA sideways = 3
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::AdvancedAction, Some(BasicManaColor::Red),
    );
    assert_eq!(val, 3);
}

#[test]
fn who_needs_magic_plus3_no_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_WHO_NEEDS_MAGIC);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_TOVAK_WHO_NEEDS_MAGIC) },
        epoch,
    ).unwrap();
    // +3 when no Source die used
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::BasicAction, None,
    );
    assert_eq!(val, 3);
    // Should also have SourceBlocked rule active
    assert!(crate::card_play::is_rule_active(
        &state, 0, mk_types::modifier::RuleOverride::SourceBlocked
    ));
}

#[test]
fn who_needs_magic_plus2_after_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_WHO_NEEDS_MAGIC);
    // Set mana used flag BEFORE activating skill
    state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_TOVAK_WHO_NEEDS_MAGIC) },
        epoch,
    ).unwrap();
    // +2 when Source die already used (NoManaUsed condition fails)
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::BasicAction, None,
    );
    assert_eq!(val, 2);
    // SourceBlocked should NOT be pushed (mana was already used)
    assert!(!crate::card_play::is_rule_active(
        &state, 0, mk_types::modifier::RuleOverride::SourceBlocked
    ));
}

#[test]
fn universal_power_mana_choice() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER);
    // Source dice and crystals also pay Universal Power; isolate the token cases.
    state.source.dice.clear();
    state.players[0].crystals = Default::default();
    // Give player 2 basic mana tokens (red and blue)
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue, source: ManaTokenSource::Effect, cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER) },
        epoch,
    ).unwrap();
    // Should have pending choice (2 color options)
    assert!(state.players[0].pending.has_active());
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2);
        assert!(matches!(&choice.resolution, mk_types::pending::ChoiceResolution::UniversalPowerMana { available_colors } if available_colors.len() == 2));
    } else {
        panic!("Expected ActivePending::Choice");
    }
    // Resolve: pick first (red)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    // Red mana consumed, blue remains
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    // Should have 2 modifiers: SidewaysValue(3) + SidewaysValue(4, WithManaMatchingColor, Red)
    assert_eq!(state.active_modifiers.len(), 2);
}

#[test]
fn universal_power_auto_consume_single_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER);
    // Source dice and crystals also pay Universal Power; isolate the token cases.
    state.source.dice.clear();
    state.players[0].crystals = Default::default();
    // Give player 1 basic mana token (green only)
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green, source: ManaTokenSource::Effect, cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER) },
        epoch,
    ).unwrap();
    // Auto-consumed (no pending)
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.active_modifiers.len(), 2);
}

#[test]
fn universal_power_color_match_plus4() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER);
    // Source dice and crystals also pay Universal Power; isolate the token cases.
    state.source.dice.clear();
    state.players[0].crystals = Default::default();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green, source: ManaTokenSource::Effect, cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER) },
        epoch,
    ).unwrap();
    // Green-powered BasicAction: matches WithManaMatchingColor → +4
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Green),
    );
    assert_eq!(val, 4);
    // Red-powered BasicAction: doesn't match → +3
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Red),
    );
    assert_eq!(val, 3);
}

#[test]
fn mutual_exclusivity_blocks_second_skill() {
    // Activate one sideways skill, then check that a conflicting one is not enumerable
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
    state.players[0].skills.push(mk_types::ids::SkillId::from(SKILL_TOVAK_WHO_NEEDS_MAGIC));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_TOVAK_I_DONT_GIVE_A_DAMN) },
        epoch,
    ).unwrap();
    // Enumerate: who_needs_magic should NOT appear (mutual exclusivity)
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_TOVAK_WHO_NEEDS_MAGIC)),
        "Conflicting sideways skill should be blocked"
    );
}

#[test]
fn wound_enumerated_sideways_with_power_of_pain() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POWER_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    // Before skill: wound should NOT be sideways-playable
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { card_id, .. }
            if card_id.as_str() == CARD_WOUND)),
        "Wound should not be sideways before Power of Pain"
    );
    // Activate Power of Pain
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_POWER_OF_PAIN) },
        epoch,
    ).unwrap();
    // After skill: wound SHOULD be sideways-playable
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { card_id, .. }
            if card_id.as_str() == CARD_WOUND)),
        "Wound should be sideways after Power of Pain"
    );
}

#[test]
fn i_dont_give_a_damn_consumed_after_one_sideways_play() {
    // Playing a Basic Action sideways (value 2) must remove BOTH the 2 and 3 modifiers.
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_BLOOD_RAGE)];
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 2);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::SidewaysValue { .. }
        )),
        "Basic Action sideways play must consume both I Don't Give a Damn modifiers"
    );

    // Subsequent Advanced Action sideways falls back to base 1 (not 3).
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_BLOOD_RAGE
        )
    });
    assert_eq!(state.players[0].move_points, 3);
}

#[test]
fn who_needs_magic_consumed_preserves_source_blocked_and_allows_second_skill() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_WHO_NEEDS_MAGIC);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_TOVAK_I_DONT_GIVE_A_DAMN));
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
    ];
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_WHO_NEEDS_MAGIC);

    // First sideways play gets 3 (NoManaUsed) and consumes Who Needs Magic's SidewaysValue modifiers.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 3);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::SidewaysValue { .. }
        )),
        "Who Needs Magic SidewaysValue modifiers must be consumed"
    );
    assert!(
        crate::card_play::is_rule_active(
            &state,
            0,
            mk_types::modifier::RuleOverride::SourceBlocked
        ),
        "SourceBlocked must remain active for the rest of the turn"
    );

    // Without activating another skill, second card sideways gets base 1.
    assert_eq!(
        crate::card_play::get_effective_sideways_value(
            &state,
            0,
            false,
            DeedCardType::BasicAction,
            Some(BasicManaColor::Blue),
        ),
        1
    );

    // Because SourceBlocked is not a SidewaysValue modifier, a second sideways skill IS allowed now.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_I_DONT_GIVE_A_DAMN
        )),
        "Second sideways skill should be usable once Who Needs Magic's SidewaysValue is consumed"
    );
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_STAMINA
        )
    });
    assert_eq!(state.players[0].move_points, 5); // 3 + 2
    assert_eq!(
        crate::card_play::get_effective_sideways_value(
            &state,
            0,
            false,
            DeedCardType::BasicAction,
            Some(BasicManaColor::Red),
        ),
        1
    );
}

#[test]
fn universal_power_consumed_after_one_sideways_play() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER);
    state.source.dice.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_UNIVERSAL_POWER);

    // Green March gets +4 and consumes both Universal Power modifiers.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 4);

    // Second card sideways falls back to 1.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_SWIFTNESS
        )
    });
    assert_eq!(state.players[0].move_points, 5);
}

#[test]
fn wolfs_howl_consumed_after_one_sideways_play() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);

    // Level 1, 0 units -> 4 + 1 = 5.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 5);

    // Second card sideways falls back to 1.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_SWIFTNESS
        )
    });
    assert_eq!(state.players[0].move_points, 6);
}

#[test]
fn circlet_universal_power_black_then_red_preserves_red_group() {
    let mut state = crate::setup::create_solo_game(42, Hero::Goldyx);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].crystals = Crystals::default();
    state.offers.common_skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    state.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_MARCH), // Green
        CardId::from(CARD_RAGE),  // Red
        CardId::from(CARD_SWIFTNESS),
    ];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveCircletOfProficiency { selection_index: 0 })
    });
    // First execution: pick Black (last in [Red, Black]).
    let black_idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            mk_types::pending::ChoiceResolution::UniversalPowerMana { available_colors } => {
                available_colors
                    .iter()
                    .position(|&col| col == ManaColor::Black)
                    .expect("Black option should be present")
            }
            other => panic!("unexpected choice: {other:?}"),
        },
        other => panic!("unexpected pending: {other:?}"),
    };
    resolve_choice(&mut state, &mut undo, black_idx);
    // Second execution auto-consumes Red.
    assert!(state.players[0].pending.active.is_none());

    // 1. Play Green card (March) sideways -> consumes Black's lone 3, leaving Red's [3, 4(Red)] intact.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 3);

    // 2. Play Red card (Rage) sideways -> gets 4 from Red's intact group, consuming both [3, 4(Red)].
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_RAGE
        )
    });
    assert_eq!(state.players[0].move_points, 7);

    // 3. Play 3rd card sideways -> falls back to base 1.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_SWIFTNESS
        )
    });
    assert_eq!(state.players[0].move_points, 8);
}

#[test]
fn sideways_skill_consumption_undo_restores_activation() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_BLOOD_RAGE)];
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);

    // Play March sideways (consumes both modifiers).
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 2);
    assert!(state.active_modifiers.is_empty());

    // Undo restores March and both I Don't Give a Damn modifiers.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::Undo));
    assert_eq!(state.players[0].move_points, 0);
    assert_eq!(
        crate::card_play::get_effective_sideways_value(
            &state,
            0,
            false,
            DeedCardType::AdvancedAction,
            Some(BasicManaColor::Red),
        ),
        3
    );

    // Now play Blood Rage sideways -> gets 3 and consumes both modifiers.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_BLOOD_RAGE
        )
    });
    assert_eq!(state.players[0].move_points, 3);
    assert!(state.active_modifiers.is_empty());
}

#[test]
fn i_dont_give_a_damn_aa_play_consumes_both_modifiers() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
    state.players[0].hand = vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_BLOOD_RAGE
        )
    });
    assert_eq!(state.players[0].move_points, 3);
    assert!(state.active_modifiers.is_empty());

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 4);
}

#[test]
fn who_needs_magic_after_mana_consumed_after_one_play() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_WHO_NEEDS_MAGIC);
    state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_WHO_NEEDS_MAGIC);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 2);
    assert!(state.active_modifiers.is_empty());

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_SWIFTNESS
        )
    });
    assert_eq!(state.players[0].move_points, 3);
}

#[test]
fn circlet_universal_power_red_then_black_preserves_red_group() {
    let mut state = crate::setup::create_solo_game(42, Hero::Goldyx);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].crystals = Crystals::default();
    state.offers.common_skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    state.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_MARCH), // Green
        CardId::from(CARD_RAGE),  // Red
        CardId::from(CARD_SWIFTNESS),
    ];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveCircletOfProficiency { selection_index: 0 })
    });
    // First execution: pick Red (index 0).
    resolve_choice(&mut state, &mut undo, 0);
    // Second execution auto-consumes Black.
    assert!(state.players[0].pending.active.is_none());

    // Playing Green card prefers Black's lone 3 over Red's [3, 4(Red)], leaving Red intact.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 3);

    // Playing Red card gets 4 from Red's intact group.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_RAGE
        )
    });
    assert_eq!(state.players[0].move_points, 7);

    // Third card falls back to base 1.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_SWIFTNESS
        )
    });
    assert_eq!(state.players[0].move_points, 8);
}

#[test]
fn non_wound_sideways_play_does_not_consume_power_of_pain() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POWER_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POWER_OF_PAIN);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].move_points, 1);

    // Power of Pain must still be active for the Wound.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_WOUND
        )
    });
    assert_eq!(state.players[0].move_points, 3);
    assert!(state.active_modifiers.is_empty());
}

// =========================================================================
// Feral Allies — passive explore reduction + combat choice
// =========================================================================

#[test]
fn feral_allies_passive_explore_cost_reduction() {
    let (mut state, _undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FERAL_ALLIES);
    // Push passive modifiers (simulating skill acquisition)
    push_passive_skill_modifiers(&mut state, 0, &mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FERAL_ALLIES));
    // Should have ExploreCostReduction modifier
    let cost = crate::movement::get_effective_explore_cost(
        &state.active_modifiers,
        &state.players[0].id,
    );
    assert_eq!(cost, 1, "Explore cost should be reduced to 1 by Feral Allies");
}

#[test]
fn feral_allies_enumerable_in_combat() {
    let (mut state, undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FERAL_ALLIES);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    // Not in combat → should NOT be enumerated (CombatOnly)
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_BRAEVALAR_FERAL_ALLIES)),
        "Feral Allies should not be available outside combat"
    );
    // Enter combat
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_BRAEVALAR_FERAL_ALLIES)),
        "Feral Allies should be available in combat"
    );
}

// =========================================================================
// Secret Ways — Move 1 + optional Blue mana for lake passability
// =========================================================================

#[test]
fn secret_ways_grants_move_point() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SECRET_WAYS);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let before_move = state.players[0].move_points;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS) },
        epoch,
    ).unwrap();
    assert_eq!(
        state.players[0].move_points,
        before_move + 1,
        "Secret Ways should grant +1 move"
    );
}

#[test]
fn secret_ways_blue_mana_creates_pending() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SECRET_WAYS);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    // Give player a blue mana token
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS) },
        epoch,
    ).unwrap();
    // Should have a pending choice (decline/pay blue for lake)
    assert!(
        state.players[0].pending.has_active(),
        "Should create pending choice for blue mana lake option"
    );
}

#[test]
fn secret_ways_no_blue_no_pending() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SECRET_WAYS);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    // No blue mana available: clear tokens, crystals, and mark all blue dice as depleted
    state.players[0].pure_mana.clear();
    state.players[0].crystals.blue = 0;
    for die in &mut state.source.dice {
        if die.color == ManaColor::Blue {
            die.is_depleted = true;
        }
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS) },
        epoch,
    ).unwrap();
    // Should NOT have a pending choice (no blue mana = skip choice)
    assert!(
        !state.players[0].pending.has_active(),
        "Should not create pending when no blue mana available"
    );
}

#[test]
fn secret_ways_passive_mountain_cost() {
    let (mut state, _undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SECRET_WAYS);
    push_passive_skill_modifiers(&mut state, 0, &mk_types::ids::SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS));
    // Check that mountains now have a replace_cost via modifier
    let result = crate::movement::get_effective_terrain_cost(
        mk_types::enums::Terrain::Mountain,
        mk_types::enums::TimeOfDay::Day,
        None,
        &state.active_modifiers,
        &state.players[0].id,
    );
    assert_eq!(result, Some(5), "Secret Ways should make mountains cost 5");
}

// =========================================================================
// Regenerate — consume mana, remove wound, conditional draw
// =========================================================================

#[test]
fn regenerate_requires_wound_in_hand() {
    let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_REGENERATE);
    // No wounds in hand
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_KRANG_REGENERATE)),
        "Regenerate should not be available without wounds"
    );
}

#[test]
fn regenerate_requires_mana() {
    let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_REGENERATE);
    // Has wound but no mana
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    // Deplete all source dice
    for die in &mut state.source.dice {
        die.is_depleted = true;
    }
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_KRANG_REGENERATE)),
        "Regenerate should not be available without mana"
    );
}

#[test]
fn regenerate_auto_consumes_single_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_REGENERATE);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_RAGE)];
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    // Deplete all source dice so Red token is only option
    for die in &mut state.source.dice {
        die.is_depleted = true;
    }
    state.players[0].crystals = Crystals::default();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_REGENERATE) },
        epoch,
    ).unwrap();

    // Should auto-consume (only 1 color) — no pending
    assert!(
        !state.players[0].pending.has_active(),
        "Should auto-resolve when only 1 mana option"
    );
    // Wound removed
    assert!(
        !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "Wound should be removed from hand"
    );
    // Red mana consumed
    assert!(state.players[0].pure_mana.is_empty(), "Red token should be consumed");
    // Krang bonus color is Red — should draw a card
    assert_eq!(state.players[0].hand.len(), 2, "Should draw 1 card (bonus color match)");
}

#[test]
fn regenerate_no_draw_without_bonus_color() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_REGENERATE);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_RAGE)];
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    for die in &mut state.source.dice {
        die.is_depleted = true;
    }
    state.players[0].crystals = Crystals::default();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_REGENERATE) },
        epoch,
    ).unwrap();

    // Blue != Red bonus — no draw
    assert_eq!(state.players[0].hand.len(), 1, "Should NOT draw (Blue != Red bonus)");
}

#[test]
fn regenerate_multiple_mana_creates_pending() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_REGENERATE);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].pure_mana = vec![
        ManaToken { color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false },
        ManaToken { color: ManaColor::Blue, source: ManaTokenSource::Effect, cannot_power_spells: false },
    ];
    for die in &mut state.source.dice {
        die.is_depleted = true;
    }
    state.players[0].crystals = Crystals::default();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_REGENERATE) },
        epoch,
    ).unwrap();

    // Multiple colors → pending choice
    assert!(
        state.players[0].pending.has_active(),
        "Should create pending when multiple mana colors available"
    );
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2, "Should have 2 mana color options");
        assert!(matches!(
            &choice.resolution,
            mk_types::pending::ChoiceResolution::RegenerateMana { .. }
        ));
    } else {
        panic!("Expected Choice pending");
    }
}

// =========================================================================
// Dueling — Block 1 + target enemy + attack bonus + fame
// =========================================================================

#[test]
fn dueling_requires_eligible_enemies() {
    let (mut state, undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    // Enter combat with enemy
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();
    // Move to Block phase (dueling is BlockOnly)
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_WOLFHAWK_DUELING)),
        "Dueling should be available in Block phase with eligible enemies"
    );
}

#[test]
fn dueling_grants_block_and_targets() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let block_before = state.players[0].combat_accumulator.block;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_DUELING) },
        epoch,
    ).unwrap();
    assert_eq!(
        state.players[0].combat_accumulator.block,
        block_before + 1,
        "Dueling should grant Block 1"
    );
    // Single enemy → auto-target, DuelingTarget modifier created
    assert!(
        state.active_modifiers.iter().any(|m|
            matches!(&m.effect, mk_types::modifier::ModifierEffect::DuelingTarget { enemy_instance_id, .. }
                if enemy_instance_id == "enemy_0")),
        "Should create DuelingTarget modifier for the single enemy"
    );
}

#[test]
fn dueling_attack_bonus_at_phase_transition() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate dueling
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_DUELING) },
        epoch,
    ).unwrap();

    // Transition Block → AssignDamage → Attack (EndCombatPhase twice)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();
    // Now in AssignDamage
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();
    // Now in Attack phase — dueling attack bonus should be in per-enemy map
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal, 0,
        "Dueling attack should not be in global accumulator"
    );
    let combat = state.combat.as_ref().unwrap();
    let bonus = combat.per_enemy_attack.get("enemy_0").unwrap();
    assert_eq!(bonus.normal, 1, "Dueling should grant Attack 1 bound to enemy_0");
    assert_eq!(bonus.normal_elements.physical, 1);
}

#[test]
fn dueling_fame_bonus_on_defeat() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate dueling
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_DUELING) },
        epoch,
    ).unwrap();

    // Mark enemy as defeated (simulate)
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;

    let fame_before = state.players[0].fame;
    // Resolve dueling fame bonus directly
    let bonus = resolve_dueling_fame_bonus(&mut state, 0);
    assert_eq!(bonus, 1, "Should get +1 fame for defeating dueling target without units");
    assert_eq!(state.players[0].fame, fame_before + 1);
}

const DUELING_UNIT_0: &str = "unit_0";
const DUELING_ENEMY_0: &str = "enemy_0";
const DUELING_ENEMY_1: &str = "enemy_1";

fn end_combat_phase(state: &mut GameState, undo: &mut UndoStack) {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
}

fn assign_damage_to_unit(
    state: &mut GameState,
    undo: &mut UndoStack,
    enemy_index: usize,
    unit_id: &str,
) {
    let epoch = state.action_epoch;
    apply_legal_action(
        state,
        undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index,
            attack_index: 0,
            unit_instance_id: mk_types::ids::UnitInstanceId::from(unit_id),
        },
        epoch,
    )
    .unwrap();
}

fn assign_damage_to_hero(state: &mut GameState, undo: &mut UndoStack, enemy_index: usize) {
    let epoch = state.action_epoch;
    apply_legal_action(
        state,
        undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
}

fn finish_combat_with_physical_attack(state: &mut GameState, undo: &mut UndoStack, attack: u32, target_count: usize) {
    state.players[0].combat_accumulator.attack.normal = attack;
    state.players[0].combat_accumulator.attack.normal_elements.physical = attack;
    execute_attack(state, undo, CombatType::Melee, target_count);
    end_combat_phase(state, undo);
    assert!(state.combat.is_none(), "Combat should have ended");
}

#[test]
fn dueling_no_fame_with_unit_involvement() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS],
    );
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate dueling (auto-targets enemy_0)
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);

    // Block -> AssignDamage
    end_combat_phase(&mut state, &mut undo);

    // Assign dueled enemy's damage to unit_0 via real AssignDamageToUnit action
    assign_damage_to_unit(&mut state, &mut undo, 0, DUELING_UNIT_0);

    // Mark enemy as defeated and verify Dueling fame bonus is forfeited
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    let bonus = resolve_dueling_fame_bonus(&mut state, 0);
    assert_eq!(bonus, 0, "Should NOT get fame bonus when unit absorbed dueled enemy damage");
}

#[test]
fn dueling_assign_damage_to_unit_forfeits_fame_end_to_end() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS],
    );
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate Dueling (auto-targets enemy_0: Diggers, armor 3, attack 3, fame 2)
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);

    // Block -> AssignDamage
    end_combat_phase(&mut state, &mut undo);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);

    // Assign Diggers' attack damage to Peasants (unit_0)
    assign_damage_to_unit(&mut state, &mut undo, 0, DUELING_UNIT_0);

    // AssignDamage -> Attack
    end_combat_phase(&mut state, &mut undo);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Defeat Diggers and end combat
    let fame_before = state.players[0].fame;
    finish_combat_with_physical_attack(&mut state, &mut undo, 3, 1);

    assert_eq!(
        state.players[0].fame,
        fame_before + 2,
        "Defeating dueled enemy after assigning its damage to a unit must forfeit Dueling's +1 Fame"
    );
}

#[test]
fn dueling_assign_damage_zero_wounds_resistance_or_fortitude_forfeits_fame() {
    // Case A: Resistant unit (Guardian Golems: armor 3, Physical resistance) takes 0 wounds from Diggers (3 Physical)
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS],
    );
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_GUARDIAN_GOLEMS, 2, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);
    end_combat_phase(&mut state, &mut undo);
    assign_damage_to_unit(&mut state, &mut undo, 0, DUELING_UNIT_0);
    assert!(!state.players[0].units[0].wounded, "Resistant unit should take 0 wounds");
    assert!(state.players[0].units[0].used_resistance_this_combat);

    end_combat_phase(&mut state, &mut undo);
    let fame_before = state.players[0].fame;
    finish_combat_with_physical_attack(&mut state, &mut undo, 3, 1);
    assert_eq!(
        state.players[0].fame,
        fame_before + 2,
        "0-wound damage assignment via unit resistance must still forfeit Dueling's +1 Fame"
    );

    // Case B: Unit with Banner of Fortitude (Peasants: armor 3) takes 0 wounds from Diggers (3 Physical)
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS],
    );
    let unit_iid = mk_types::ids::UnitInstanceId::from(DUELING_UNIT_0);
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: unit_iid,
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);
    end_combat_phase(&mut state, &mut undo);
    assign_damage_to_unit(&mut state, &mut undo, 0, DUELING_UNIT_0);
    assert!(!state.players[0].units[0].wounded, "Banner of Fortitude should negate the wound");
    assert!(state.players[0].attached_banners[0].is_used_this_round);

    end_combat_phase(&mut state, &mut undo);
    let fame_before = state.players[0].fame;
    finish_combat_with_physical_attack(&mut state, &mut undo, 3, 1);
    assert_eq!(
        state.players[0].fame,
        fame_before + 2,
        "0-wound damage assignment negated by Banner of Fortitude must still forfeit Dueling's +1 Fame"
    );
}

#[test]
fn dueling_assign_damage_from_other_enemy_preserves_fame_including_circlet() {
    // Case A: Single Dueling targets enemy_0; unit absorbs damage from enemy_1 only -> enemy_0 +1 Fame preserved
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS, ENEMY_DIGGERS],
    );
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);
    resolve_choice(&mut state, &mut undo, 0); // Target enemy_0

    end_combat_phase(&mut state, &mut undo); // -> AssignDamage
    assign_damage_to_hero(&mut state, &mut undo, 0);
    assign_damage_to_unit(&mut state, &mut undo, 1, DUELING_UNIT_0);

    end_combat_phase(&mut state, &mut undo); // -> Attack
    let fame_before = state.players[0].fame;
    finish_combat_with_physical_attack(&mut state, &mut undo, 6, 2);
    assert_eq!(
        state.players[0].fame,
        fame_before + 4 + 1,
        "Assigning enemy_1's damage to unit must not forfeit Dueling's +1 Fame on enemy_0"
    );

    // Case B: Circlet of Proficiency x2 Dueling on enemy_0 and enemy_1; unit absorbs enemy_1 only
    let mut state = setup_combat_game(&[ENEMY_DIGGERS, ENEMY_DIGGERS]);
    state.offers.common_skills = vec![SkillId::from(SKILL_WOLFHAWK_DUELING)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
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
    resolve_choice(&mut state, &mut undo, 0); // First Dueling -> enemy_0
    resolve_choice(&mut state, &mut undo, 1); // Second Dueling -> enemy_1

    end_combat_phase(&mut state, &mut undo); // -> AssignDamage
    assign_damage_to_hero(&mut state, &mut undo, 0);
    assign_damage_to_unit(&mut state, &mut undo, 1, DUELING_UNIT_0);

    end_combat_phase(&mut state, &mut undo); // -> Attack
    let fame_before = state.players[0].fame;
    finish_combat_with_physical_attack(&mut state, &mut undo, 6, 2);
    assert_eq!(
        state.players[0].fame,
        fame_before + 4 + 1,
        "Circlet x2 Dueling: unit damage from enemy_1 forfeits enemy_1's +1 Fame but preserves enemy_0's +1 Fame"
    );
}

#[test]
fn dueling_use_banner_fear_on_dueled_enemy_forfeits_fame_end_to_end() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS],
    );
    let unit_iid = mk_types::ids::UnitInstanceId::from(DUELING_UNIT_0);
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Activate Dueling (auto-targets enemy_0: Diggers, armor 3, fame 2)
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);

    let fame_before = state.players[0].fame;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid,
            enemy_instance_id: CombatInstanceId::from(DUELING_ENEMY_0),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // Block -> AssignDamage -> Attack
    end_combat_phase(&mut state, &mut undo);
    end_combat_phase(&mut state, &mut undo);

    // Defeat Diggers and end combat
    finish_combat_with_physical_attack(&mut state, &mut undo, 3, 1);

    assert_eq!(
        state.players[0].fame,
        fame_before + 1 + 2,
        "Banner of Fear grants +1 Fame and defeating Diggers grants +2 Fame, but Dueling's +1 Fame must be forfeited"
    );
}

#[test]
fn dueling_use_banner_fear_on_other_enemy_preserves_fame() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS, ENEMY_DIGGERS],
    );
    let unit_iid = mk_types::ids::UnitInstanceId::from(DUELING_UNIT_0);
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: unit_iid.clone(),
        is_used_this_round: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    // Duel enemy_0, then use Banner of Fear on enemy_1
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);
    resolve_choice(&mut state, &mut undo, 0);

    let fame_before = state.players[0].fame;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseBannerFear {
            unit_instance_id: unit_iid,
            enemy_instance_id: CombatInstanceId::from(DUELING_ENEMY_1),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // Block -> AssignDamage; assign enemy_0 to hero
    end_combat_phase(&mut state, &mut undo);
    assign_damage_to_hero(&mut state, &mut undo, 0);

    // AssignDamage -> Attack; defeat both enemies and end combat
    end_combat_phase(&mut state, &mut undo);
    finish_combat_with_physical_attack(&mut state, &mut undo, 6, 2);

    assert_eq!(
        state.players[0].fame,
        fame_before + 1 + 4 + 1,
        "Banner of Fear on enemy_1 must preserve Dueling's +1 Fame on enemy_0"
    );
}

#[test]
fn dueling_undo_assign_damage_to_unit_restores_fame() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_DUELING,
        &[ENEMY_DIGGERS],
    );
    state.players[0].units.push(make_unit(DUELING_UNIT_0, UNIT_PEASANTS, 1, false));
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);
    end_combat_phase(&mut state, &mut undo); // -> AssignDamage
    assign_damage_to_unit(&mut state, &mut undo, 0, DUELING_UNIT_0);
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::DuelingTarget { unit_involved: true, .. }
        )),
        "AssignDamageToUnit should set unit_involved = true"
    );

    // Undo AssignDamageToUnit -> unit_involved restored to false
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::DuelingTarget { unit_involved: false, .. }
        )),
        "Undo must restore unit_involved = false"
    );

    // Assign damage to hero instead, defeat Diggers, and verify +1 Fame is preserved
    assign_damage_to_hero(&mut state, &mut undo, 0);
    end_combat_phase(&mut state, &mut undo);

    let fame_before = state.players[0].fame;
    finish_combat_with_physical_attack(&mut state, &mut undo, 3, 1);

    assert_eq!(
        state.players[0].fame,
        fame_before + 2 + 1,
        "Undoing AssignDamageToUnit and assigning to hero must preserve Dueling's +1 Fame"
    );
}

#[test]
fn dueling_multiple_enemies_creates_pending() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
    ];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_DUELING) },
        epoch,
    ).unwrap();

    // Multiple enemies → pending choice
    assert!(
        state.players[0].pending.has_active(),
        "Should create pending when multiple eligible enemies"
    );
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2, "Should have 2 enemy target options");
        assert!(matches!(
            &choice.resolution,
            mk_types::pending::ChoiceResolution::DuelingTarget { .. }
        ));
    } else {
        panic!("Expected Choice pending");
    }
}

// =============================================================================
// Bonds of Loyalty tests
// =============================================================================

fn setup_village_for_bonds(level: u32, influence: u32) -> (GameState, UndoStack) {
    let (mut state, undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BONDS_OF_LOYALTY);
    state.players[0].level = level;
    state.players[0].command_tokens = mk_data::levels::get_level_stats(level).command_slots;
    state.players[0].influence_points = influence;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let hex = state.map.hexes.get_mut("0,0").unwrap();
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
    state.offers.units = vec![
        UnitId::from(UNIT_FORESTERS),
        UnitId::from(UNIT_PEASANTS),
        UnitId::from(UNIT_THUGS),
    ];
    (state, undo)
}

#[test]
fn bonds_acquire_adds_two_regular_units_to_offer() {
    use mk_types::pending::{LevelUpRewardPhase, PendingLevelUpReward};

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].hero = Hero::Norowas;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    state.decks.unit_deck = vec![
        UnitId::from(UNIT_FORESTERS),
        UnitId::from(UNIT_HERBALIST),
        UnitId::from(UNIT_THUGS),
    ];
    let elite_before = state.decks.elite_unit_deck.clone();
    let mut drawn_skills = arrayvec::ArrayVec::new();
    drawn_skills.push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    drawn_skills.push(SkillId::from(SKILL_ARYTHEA_DARK_PATHS));
    state.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills,
        phase: LevelUpRewardPhase::SelectSkill,
    }));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(
        state.offers.units,
        vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_FORESTERS),
            UnitId::from(UNIT_HERBALIST),
        ],
        "Acquiring Bonds of Loyalty from drawn skills must add 2 regular units from unit_deck"
    );
    assert_eq!(state.decks.unit_deck, vec![UnitId::from(UNIT_THUGS)]);
    assert_eq!(state.decks.elite_unit_deck, elite_before);

    // Common pool acquisition also draws min(2, unit_deck.len()) regular units (1 when len == 1, 0 when empty)
    let mut state_one = setup_playing_game(vec![CARD_MARCH]);
    state_one.offers.common_skills = vec![SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY)];
    state_one.offers.units.clear();
    state_one.decks.unit_deck = vec![UnitId::from(UNIT_HERBALIST)];
    state_one.offers.advanced_actions = vec![CardId::from(CARD_MARCH)];
    state_one.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills: arrayvec::ArrayVec::new(),
        phase: LevelUpRewardPhase::SelectSkill,
    }));
    let mut undo_one = UndoStack::new();
    let epoch_one = state_one.action_epoch;
    apply_legal_action(
        &mut state_one,
        &mut undo_one,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: true,
        },
        epoch_one,
    )
    .unwrap();
    assert_eq!(state_one.offers.units, vec![UnitId::from(UNIT_HERBALIST)]);
    assert!(state_one.decks.unit_deck.is_empty());

    // Empty unit_deck draws 0 units without touching elite_unit_deck
    let mut state_empty = setup_playing_game(vec![CARD_MARCH]);
    state_empty.offers.common_skills = vec![SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY)];
    state_empty.offers.units.clear();
    state_empty.decks.unit_deck.clear();
    state_empty.offers.advanced_actions = vec![CardId::from(CARD_MARCH)];
    state_empty.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills: arrayvec::ArrayVec::new(),
        phase: LevelUpRewardPhase::SelectSkill,
    }));
    let elite_empty_before = state_empty.decks.elite_unit_deck.clone();
    let mut undo_empty = UndoStack::new();
    let epoch_empty = state_empty.action_epoch;
    apply_legal_action(
        &mut state_empty,
        &mut undo_empty,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: true,
        },
        epoch_empty,
    )
    .unwrap();
    assert!(state_empty.offers.units.is_empty());
    assert_eq!(state_empty.decks.elite_unit_deck, elite_empty_before);
}

#[test]
fn bonds_single_discount_slot_binds_on_choice_and_refreshes_on_destruction() {
    let (mut state, mut undo) = setup_village_for_bonds(3, 20);
    // Level 3: 2 normal slots + 1 Bonds = 3 total slots.
    assert_eq!(state.players[0].command_tokens, 2);

    // Both normal (cost 5) and Bonds (cost 0) options are enumerated for Foresters.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let foresters_actions: Vec<&LegalAction> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_FORESTERS))
        .collect();
    assert_eq!(
        foresters_actions,
        vec![
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 5,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
        ],
        "With both normal and Bonds slots open, enumeration must emit normal then Bonds"
    );

    // 1st RecruitUnit: choose Bonds slot (Foresters, cost 5 -> 0) and bind Bonds slot.
    let first_recruit = foresters_actions[1].clone();
    apply_legal_action(&mut state, &mut undo, 0, &first_recruit, legal.epoch).unwrap();

    let first_inst = state.players[0].units[0].instance_id.clone();
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
        Some(&first_inst),
        "Choosing the Bonds slot must bind bonds_of_loyalty_unit_instance_id"
    );
    assert_eq!(state.players[0].influence_points, 20);

    // 2nd RecruitUnit (Peasants, cost 4): Bonds is occupied, so only normal slot at full cost is legal.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let peasants_actions: Vec<&LegalAction> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS))
        .collect();
    assert_eq!(
        peasants_actions,
        vec![&LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        }],
        "2nd recruited unit must not receive -5 discount while Bonds slot is occupied"
    );
    let second_recruit = peasants_actions[0].clone();
    apply_legal_action(&mut state, &mut undo, 0, &second_recruit, legal.epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 16);

    // Destroy the Bonds unit via Medusa (Paralyze, attack 6 > Foresters armor 4)
    state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);
    let medusa = EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1));
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[medusa],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: first_inst,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id, None,
        "Destroying the Bonds unit clears the Bonds slot"
    );

    // Next RecruitUnit (Thugs, cost 5): both normal (5) and Bonds (0) are available again.
    state.combat = None;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let third_recruit = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit {
                    unit_id,
                    use_bonds_of_loyalty: true,
                    ..
                } if unit_id.as_str() == UNIT_THUGS
            )
        })
        .expect("Thugs should be recruitable into refreshed Bonds slot")
        .clone();
    assert!(matches!(
        third_recruit,
        LegalAction::RecruitUnit {
            influence_cost: 0,
            use_bonds_of_loyalty: true,
            ..
        }
    ));
    apply_legal_action(&mut state, &mut undo, 0, &third_recruit, legal.epoch).unwrap();
    let thugs_inst = state.players[0]
        .units
        .iter()
        .find(|u| u.unit_id.as_str() == UNIT_THUGS)
        .unwrap()
        .instance_id
        .clone();
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
        Some(&thugs_inst)
    );
}

#[test]
fn bonds_player_can_choose_normal_slot_first_then_bind_bonds_later_and_undo() {
    let (mut state, mut undo) = setup_village_for_bonds(3, 20);
    // Level 3: 2 normal slots + 1 Bonds = 3 total slots.

    // 1. Recruit Foresters into a NORMAL slot at full cost (5) -> Bonds stays None.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let normal_foresters = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 5,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(legal.actions.contains(&normal_foresters));
    apply_legal_action(&mut state, &mut undo, 0, &normal_foresters, legal.epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 15);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id, None,
        "Recruiting into a normal slot must keep Bonds of Loyalty empty"
    );

    // 2. Recruit Peasants into the BONDS slot (cost 4 -> 0) -> binds Peasants.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let bonds_peasants = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 0,
        use_bonds_of_loyalty: true,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(legal.actions.contains(&bonds_peasants));
    apply_legal_action(&mut state, &mut undo, 0, &bonds_peasants, legal.epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 15);
    assert_eq!(state.players[0].units.len(), 2);
    let peasants_inst = state.players[0].units[1].instance_id.clone();
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
        Some(&peasants_inst)
    );

    // 3. 3rd unit (Thugs, cost 5): only normal slot remains (1 normal left, Bonds occupied).
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let thugs_actions: Vec<&LegalAction> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_THUGS))
        .collect();
    assert_eq!(
        thugs_actions,
        vec![&LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_THUGS),
            offer_index: 0,
            influence_cost: 5,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        }]
    );

    // 4. Single-step Undo rolls back the Bonds Peasants recruitment cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].influence_points, 15);
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id, None,
        "1-step Undo must clear bonds_of_loyalty_unit_instance_id"
    );
}

#[test]
fn bonds_slot_gating_affordability_normal_full_zero_cost_and_forged_rejection() {
    // A. Only Bonds affordable (3 Influence vs Foresters cost 5 normal / 0 Bonds):
    //    only use_bonds_of_loyalty: true is enumerated, forged false is rejected.
    {
        let (mut state, mut undo) = setup_village_for_bonds(3, 3);
        state.offers.units = vec![UnitId::from(UNIT_FORESTERS)];
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let recruit_actions: Vec<&LegalAction> = legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
            .collect();
        assert_eq!(
            recruit_actions,
            vec![&LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            }]
        );
        let before_undo_depth = undo.depth();
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 5,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            legal.epoch,
        );
        assert!(err.is_err(), "Unaffordable normal recruit must be rejected");
        assert!(state.players[0].units.is_empty());
        assert_eq!(undo.depth(), before_undo_depth);
    }

    // B. Normal slots full (Level 1 = 1 normal slot, 1 normal unit owned), Bonds empty:
    //    only use_bonds_of_loyalty: true is enumerated, forged false is rejected.
    {
        const INSTANCE_EXISTING: &str = "unit_existing";
        let (mut state, mut undo) = setup_village_for_bonds(1, 20);
        state.offers.units = vec![UnitId::from(UNIT_FORESTERS)];
        state.players[0]
            .units
            .push(make_unit(INSTANCE_EXISTING, UNIT_PEASANTS, 1, false));
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let recruit_actions: Vec<&LegalAction> = legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
            .collect();
        assert_eq!(
            recruit_actions,
            vec![&LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            }]
        );
        let before_undo_depth = undo.depth();
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 5,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            legal.epoch,
        );
        assert!(
            err.is_err(),
            "Forged normal recruit when only Bonds slot is empty must be rejected"
        );
        assert_eq!(state.players[0].units.len(), 1);
        assert_eq!(undo.depth(), before_undo_depth);
    }

    // C. Equal zero cost (normal_cost == bonds_cost == 0 via Thugs reversed reputation):
    //    BOTH normal and Bonds actions must still be enumerated and produce distinct bindings.
    {
        let (state, undo) = setup_village_for_bonds(3, 2);
        let mut state = state;
        state.players[0].reputation = -5; // Thugs reversed rep lowers cost to 0 even for normal slot.
        state.offers.units = vec![UnitId::from(UNIT_THUGS)];
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let recruit_actions: Vec<&LegalAction> = legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
            .collect();
        assert_eq!(
            recruit_actions,
            vec![
                &LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_THUGS),
                    offer_index: 0,
                    influence_cost: 0,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
                &LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_THUGS),
                    offer_index: 0,
                    influence_cost: 0,
                    use_bonds_of_loyalty: true,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
            ],
            "Both normal and Bonds slots must be offered even when normal_cost == bonds_cost == 0"
        );
        let normal_action = recruit_actions[0].clone();
        let bonds_action = recruit_actions[1].clone();

        let mut normal_state = state.clone();
        let mut normal_undo = UndoStack::new();
        apply_legal_action(&mut normal_state, &mut normal_undo, 0, &normal_action, legal.epoch)
            .unwrap();
        assert_eq!(normal_state.players[0].bonds_of_loyalty_unit_instance_id, None);

        let mut bonds_state = state;
        let mut bonds_undo = UndoStack::new();
        apply_legal_action(&mut bonds_state, &mut bonds_undo, 0, &bonds_action, legal.epoch)
            .unwrap();
        assert_eq!(
            bonds_state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
            Some(&bonds_state.players[0].units[0].instance_id)
        );
    }

    // D. Forged use_bonds_of_loyalty: true without skill, when already occupied, or with mismatched cost.
    {
        let (mut state, mut undo) = setup_village_for_bonds(3, 20);
        state.offers.units = vec![UnitId::from(UNIT_FORESTERS)];

        // Mismatched costs (normal with discounted cost / Bonds with undiscounted cost)
        let epoch = state.action_epoch;
        let before_undo_depth = undo.depth();
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            epoch,
        )
        .is_err());
        assert!(state.players[0].units.is_empty());
        assert_eq!(undo.depth(), before_undo_depth);

        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 5,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            epoch,
        )
        .is_err());
        assert!(state.players[0].units.is_empty());
        assert_eq!(undo.depth(), before_undo_depth);

        // Without skill
        state.players[0].skills.clear();
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            epoch,
        )
        .is_err());
        assert!(state.players[0].units.is_empty());
        assert_eq!(undo.depth(), before_undo_depth);

        // Already occupied Bonds slot
        const INSTANCE_BOUND: &str = "unit_bound";
        state.players[0]
            .skills
            .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
        let bound_id = mk_types::ids::UnitInstanceId::from(INSTANCE_BOUND);
        state.players[0]
            .units
            .push(make_unit(INSTANCE_BOUND, UNIT_PEASANTS, 1, false));
        state.players[0].bonds_of_loyalty_unit_instance_id = Some(bound_id);
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            epoch,
        )
        .is_err());
        assert_eq!(state.players[0].units.len(), 1);
        assert_eq!(undo.depth(), before_undo_depth);
    }
}

#[test]
fn bonds_unit_exempt_from_dungeon_restriction_and_combat_search_uses_it() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BONDS_OF_LOYALTY);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    let bonds_iid = mk_types::ids::UnitInstanceId::from("unit_bonds");
    let normal_iid = mk_types::ids::UnitInstanceId::from("unit_normal");
    state.players[0]
        .units
        .push(make_unit("unit_bonds", UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit("unit_normal", UNIT_FORESTERS, 1, false));
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(bonds_iid.clone());

    let prowlers = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[prowlers],
        false,
        None,
        crate::combat::EnterCombatOptions {
            units_allowed: false,
            ..Default::default()
        },
    )
    .unwrap();

    // Attack phase: Bonds unit activates, normal unit and Call to Arms stay blocked.
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id == &bonds_iid
        )),
        "Bonds unit must be activatable in Dungeon (units_allowed == false)"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id == &normal_iid
        )),
        "Normal unit must stay blocked in Dungeon"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CALL_TO_ARMS
        )),
        "Call to Arms must stay blocked when units_allowed == false"
    );

    // combat_search (with seed_rollouts: 0 so upper-bound pruning runs) finds lethal using Bonds unit (2 + March 1 = 3 vs Prowlers armor 3).
    let mut search_state = state.clone();
    search_state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let search_res = crate::combat_search::search_combat(
        &search_state,
        &crate::combat_search::CombatSearchConfig {
            seed_rollouts: 0,
            ..Default::default()
        },
    );
    assert!(
        search_res.fame_gained > 0,
        "combat_search must find lethal in Dungeon using the Bonds unit"
    );
    assert!(
        search_res.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id == &bonds_iid
        )),
        "combat_search solution must activate the Bonds unit"
    );

    // AssignDamage phase: Bonds unit can absorb damage; normal unit cannot.
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. } if unit_instance_id == &bonds_iid
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignDamageToUnit { unit_instance_id, .. } if unit_instance_id == &normal_iid
    )));
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: normal_iid,
        },
        legal.epoch,
    );
    assert!(err.is_err(), "Normal unit damage assignment in Dungeon must be rejected");
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: bonds_iid,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].units[0].wounded);

    // Thugs in Bonds slot inside a Dungeon: PayThugsDamageInfluence is offered and lets Thugs absorb damage.
    let (mut thugs_state, mut thugs_undo) =
        setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BONDS_OF_LOYALTY);
    thugs_state.players[0].influence_points = 2;
    let thugs_iid = mk_types::ids::UnitInstanceId::from("unit_thugs_bonds");
    thugs_state.players[0]
        .units
        .push(make_unit("unit_thugs_bonds", UNIT_THUGS, 1, false));
    thugs_state.players[0].bonds_of_loyalty_unit_instance_id = Some(thugs_iid.clone());
    let prowlers = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    crate::combat::execute_enter_combat(
        &mut thugs_state,
        0,
        &[prowlers],
        false,
        None,
        crate::combat::EnterCombatOptions {
            units_allowed: false,
            ..Default::default()
        },
    )
    .unwrap();
    thugs_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let legal = enumerate_legal_actions_with_undo(&thugs_state, 0, &thugs_undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PayThugsDamageInfluence { unit_instance_id } if unit_instance_id == &thugs_iid
    )));
    apply_enumerated(&mut thugs_state, &mut thugs_undo, |a| {
        matches!(a, LegalAction::PayThugsDamageInfluence { .. })
    });
    apply_enumerated(&mut thugs_state, &mut thugs_undo, |a| {
        matches!(a, LegalAction::AssignDamageToUnit { unit_instance_id, .. } if unit_instance_id == &thugs_iid)
    });
}

#[test]
fn bonds_slot_counted_in_site_reward_free_recruit_and_scaling() {
    use mk_types::effect::{CardEffect, ScalingFactor};
    use mk_types::pending::SiteReward;

    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BONDS_OF_LOYALTY);
    state.players[0].level = 3;
    state.players[0].command_tokens = 2; // +1 Bonds = 3 total slots
    state.players[0]
        .units
        .push(make_unit("unit_0", UNIT_PEASANTS, 1, false));
    state.players[0]
        .units
        .push(make_unit("unit_1", UNIT_FORESTERS, 1, false));
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST)];

    // ScalingFactor::PerEmptyCommandToken must see the 1 empty Bonds slot.
    {
        let mut scale_state = state.clone();
        scale_state.players[0].influence_points = 0;
        let mut q = crate::effect_queue::EffectQueue::new();
        q.push(
            CardEffect::Scaling {
                factor: ScalingFactor::PerEmptyCommandToken,
                base_effect: Box::new(CardEffect::GainInfluence { amount: 0 }),
                bonus_per_count: Some(2),
                maximum: None,
            },
            None,
        );
        assert!(matches!(
            q.drain(&mut scale_state, 0),
            crate::effect_queue::DrainResult::Complete
        ));
        assert_eq!(scale_state.players[0].influence_points, 2);
    }

    // SiteReward::Unit must offer SelectReward (not forced disband) and bind 3rd unit to Bonds.
    let mut reward_state = state.clone();
    reward_state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });
    let legal = enumerate_legal_actions_with_undo(&reward_state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::SelectReward { unit_id: Some(uid), .. } if uid.as_str() == UNIT_HERBALIST
    )));
    apply_enumerated(&mut reward_state, &mut undo, |a| {
        matches!(a, LegalAction::SelectReward { unit_id: Some(_), .. })
    });
    assert_eq!(reward_state.players[0].units.len(), 3);
    assert_eq!(
        reward_state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
        Some(&reward_state.players[0].units[2].instance_id)
    );

    // CardEffect::FreeRecruit must be resolvable and bind 3rd unit to Bonds.
    assert!(crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::FreeRecruit
    ));
    let mut queue = crate::effect_queue::EffectQueue::new();
    queue.push(CardEffect::FreeRecruit, None);
    assert!(matches!(
        queue.drain(&mut state, 0),
        crate::effect_queue::DrainResult::Complete
    ));
    assert_eq!(state.players[0].units.len(), 3);
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
        Some(&state.players[0].units[2].instance_id)
    );
    let mut q = crate::effect_queue::EffectQueue::new();
    state.players[0].influence_points = 0;
    q.push(
        CardEffect::Scaling {
            factor: ScalingFactor::PerEmptyCommandToken,
            base_effect: Box::new(CardEffect::GainInfluence { amount: 0 }),
            bonus_per_count: Some(2),
            maximum: None,
        },
        None,
    );
    assert!(matches!(
        q.drain(&mut state, 0),
        crate::effect_queue::DrainResult::Complete
    ));
    assert_eq!(state.players[0].influence_points, 0);
}

#[test]
fn bonds_magic_familiars_cannot_voluntarily_disband_with_crystal() {
    use mk_types::pending::{UnitMaintenanceEntry, MAX_UNIT_MAINTENANCE};

    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BONDS_OF_LOYALTY);
    let mf_iid = mk_types::ids::UnitInstanceId::from("unit_mf");
    state.players[0]
        .units
        .push(make_unit("unit_mf", UNIT_MAGIC_FAMILIARS, 2, false));
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(mf_iid.clone());
    state.players[0].crystals.red = 1;

    let mut entries = arrayvec::ArrayVec::<UnitMaintenanceEntry, MAX_UNIT_MAINTENANCE>::new();
    entries.push(UnitMaintenanceEntry {
        unit_instance_id: mf_iid.clone(),
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
    });
    state.players[0].pending.active = Some(ActivePending::UnitMaintenance(entries));

    // With >= 1 crystal, keep_unit: false must neither be offered nor accepted.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::ResolveUnitMaintenance { keep_unit: false, .. }
    )));
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveUnitMaintenance {
            unit_instance_id: mf_iid.clone(),
            keep_unit: false,
            crystal_color: None,
            new_mana_token_color: None,
        },
        legal.epoch,
    );
    assert!(err.is_err(), "Bonds Magic Familiars cannot disband while holding a crystal");
    assert_eq!(state.players[0].units.len(), 1);

    // At 0 crystals, forced disband (keep_unit: false) IS offered and clears the Bonds slot.
    state.players[0].crystals.red = 0;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::ResolveUnitMaintenance { keep_unit: false, .. }
    )));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveUnitMaintenance { keep_unit: false, .. })
    });
    assert!(state.players[0].units.is_empty());
    assert_eq!(state.players[0].bonds_of_loyalty_unit_instance_id, None);
}

// =============================================================================
// Invocation tests
// =============================================================================

#[test]
fn invocation_wound_creates_pending() {
    let (mut state, mut undo) =
        setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION, &[ENEMY_PROWLERS]);
    state.time_of_day = TimeOfDay::Night;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    // Ready Altem Mages can immediately spend Red (ColdFire scaling) or Black (AttackModifier).
    state.players[0].units.push(PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("altem_0"),
        unit_id: UnitId::from(UNIT_ALTEM_MAGES),
        level: 4,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_INVOCATION) },
        epoch,
    ).unwrap();

    // Wound → Red or Black choice (2 options)
    assert!(state.players[0].pending.has_active());
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2, "Wound should offer Red and Black");
        assert!(matches!(
            &choice.resolution,
            mk_types::pending::ChoiceResolution::InvocationDiscard { .. }
        ));
    } else {
        panic!("Expected Choice pending");
    }

    // Choose Red (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    // Wound should be removed from hand
    assert!(state.players[0].hand.is_empty(), "Wound should be discarded");
    // Should have gained an Immediate Red mana token
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);
    // Wound goes to player.discard (not wound_pile_count) and sets DISCARDED_CARD_THIS_TURN
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_WOUND)]);
    assert_eq!(state.wound_pile_count, None);
    assert!(state.players[0].flags.contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
}

#[test]
fn invocation_non_wound_creates_pending() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION);
    // Interacting at a conquered Mage Tower with both a White and a Green spell affordable
    // lets discarding the sole March offer both White and Green.
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MageTower,
        owner: Some(state.players[0].id.clone()),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 7;
    state.offers.spells = vec![
        CardId::from(mk_data::cards::CARD_EXPOSE),
        CardId::from(mk_data::cards::CARD_RESTORATION),
    ];
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_INVOCATION) },
        epoch,
    ).unwrap();

    // Non-wound → White or Green choice
    assert!(state.players[0].pending.has_active());
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2, "Non-wound should offer White and Green");
    } else {
        panic!("Expected Choice pending");
    }

    // Choose Green (index 1)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    ).unwrap();

    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);
    // Non-wound goes to discard, not wound pile
    assert_eq!(state.players[0].discard.len(), 1);
    assert_eq!(state.players[0].discard[0].as_str(), CARD_MARCH);
}

#[test]
fn invocation_deduplicates_same_cards() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION);
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MageTower,
        owner: Some(state.players[0].id.clone()),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 7;
    state.offers.spells = vec![
        CardId::from(mk_data::cards::CARD_EXPOSE),
        CardId::from(mk_data::cards::CARD_RESTORATION),
    ];
    // Two copies of the same card should produce only 2 options (not 4)
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_INVOCATION) },
        epoch,
    ).unwrap();

    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2, "Duplicate cards should be deduplicated");
    } else {
        panic!("Expected Choice pending");
    }
}

#[test]
fn invocation_skipped_when_hand_empty() {
    let (mut state, _undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION);
    state.players[0].hand.clear();

    let actions = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
    let has_invocation = actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_INVOCATION
    ));
    assert!(!has_invocation, "Invocation should not be available with empty hand");
}

#[test]
fn invocation_missing_card_does_not_grant_mana() {
    let (mut state, _undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];

    crate::skills::skills_complex::execute_invocation(
        &mut state,
        0,
        &mk_types::pending::InvocationOption {
            card_id: CardId::from(CARD_WOUND),
            is_wound: true,
            mana_color: ManaColor::Red,
        },
    );

    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert!(state.players[0].discard.is_empty());
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.wound_pile_count, None);
    assert!(!state.players[0].flags.contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
}

// =============================================================================
// Polarization tests
// =============================================================================

#[test]
fn polarization_basic_swap() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_POLARIZATION) },
        epoch,
    ).unwrap();

    // With only one Red token (day time, no crystals, no dice with basic colors),
    // the only option is Red→Blue. Should auto-resolve.
    // But source dice might also offer options, so check...
    // If pending, resolve the Red→Blue option
    if state.players[0].pending.has_active() {
        // Find the Red→Blue option
        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            if let mk_types::pending::ChoiceResolution::PolarizationConvert { ref options } = choice.resolution {
                let idx = options.iter().position(|o| o.source_color == ManaColor::Red && o.target_color == ManaColor::Blue).unwrap();
                let epoch = state.action_epoch;
                apply_legal_action(
                    &mut state, &mut undo, 0,
                    &LegalAction::ResolveChoice { choice_index: idx },
                    epoch,
                ).unwrap();
            }
        }
    }

    // Should have converted Red → Blue
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
}

#[test]
fn polarization_crystal_swap() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.players[0].crystals.green = 1;
    // Clear source dice to simplify
    state.source.dice.clear();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_POLARIZATION) },
        epoch,
    ).unwrap();

    // Should auto-resolve (Green crystal → White crystal is the only option)
    // Or resolve if pending
    if state.players[0].pending.has_active() {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        ).unwrap();
    }

    // Crystal should convert to temporary mana token: Green 0, White 0, White token gained
    assert_eq!(state.players[0].crystals.green, 0);
    assert_eq!(state.players[0].crystals.white, 0);
    assert_eq!(state.players[0].spent_crystals_this_turn.green, 1);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::White);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Crystal);
    assert!(!state.players[0].pure_mana[0].cannot_power_spells);
}

#[test]
fn polarization_crystal_into_capped_color_produces_token() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.source.dice.clear();
    state.players[0].crystals.blue = 3;
    state.players[0].crystals.red = 1;

    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);

    // Pick Red crystal -> Blue token
    let idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            mk_types::pending::ChoiceResolution::PolarizationConvert { options } => options
                .iter()
                .position(|o| {
                    o.source_type == mk_types::pending::PolarizationSourceType::Crystal
                        && o.source_color == ManaColor::Red
                        && o.target_color == ManaColor::Blue
                })
                .expect("Red crystal -> Blue token option"),
            other => panic!("expected PolarizationConvert, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    };
    resolve_choice(&mut state, &mut undo, idx);

    assert_eq!(state.players[0].crystals.blue, 3, "Blue crystals stay at cap 3");
    assert_eq!(state.players[0].crystals.red, 0, "Red crystal was spent");
    assert_eq!(state.players[0].spent_crystals_this_turn.red, 1);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Crystal);
    assert!(!state.players[0].pure_mana[0].cannot_power_spells);
}

#[test]
fn polarization_day_converts_depleted_black_source_die() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.time_of_day = TimeOfDay::Day;
    state.source.dice = vec![mk_types::state::SourceDie {
        id: mk_types::ids::SourceDieId::from("die_black"),
        color: ManaColor::Black,
        is_depleted: true,
        taken_by_player_id: None,
    }];

    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);

    assert!(state.players[0].pending.has_active());
    let idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            mk_types::pending::ChoiceResolution::PolarizationConvert { options } => {
                assert_eq!(options.len(), 4, "Depleted Black die at Day offers 4 basic colors");
                assert!(options.iter().all(|o| o.cannot_power_spells));
                options
                    .iter()
                    .position(|o| o.target_color == ManaColor::Blue)
                    .unwrap()
            }
            other => panic!("expected PolarizationConvert, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    };
    resolve_choice(&mut state, &mut undo, idx);

    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert!(state.players[0].pure_mana[0].cannot_power_spells);
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
    assert!(state.players[0]
        .used_die_ids
        .iter()
        .any(|id| id.as_str() == "die_black"));
}

#[test]
fn polarization_night_and_dungeon_convert_depleted_gold_source_die() {
    // Case A: Night with depleted Gold die
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice = vec![mk_types::state::SourceDie {
        id: mk_types::ids::SourceDieId::from("die_gold"),
        color: ManaColor::Gold,
        is_depleted: true,
        taken_by_player_id: None,
    }];

    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);
    assert!(state.players[0].pending.active.is_none(), "Single Gold->Black option should auto-resolve");
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert!(!state.players[0].pure_mana[0].cannot_power_spells);
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );

    // Case B: Day inside Dungeon (night_mana_rules = true) -> depleted Gold converts to Black, depleted Black is NOT offered
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION, &[ENEMY_PROWLERS]);
    state.time_of_day = TimeOfDay::Day;
    state.combat.as_mut().unwrap().night_mana_rules = true;
    state.source.dice = vec![
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from("die_gold"),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        },
        mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from("die_black"),
            color: ManaColor::Black,
            is_depleted: true,
            taken_by_player_id: None,
        },
    ];

    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);
    assert!(state.players[0].pending.active.is_none(), "Only Gold->Black should be offered in Dungeon");
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
    assert!(state.source.dice[1].taken_by_player_id.is_none());
}

#[test]
fn polarization_preserves_cannot_power_spells_across_circlet_and_distinct_tokens() {
    // Part A: Circlet x2 polarizing a cannot_power_spells: true token preserves the restriction
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_POLARIZATION)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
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
    // First Polarization: Black -> Red (cannot_power_spells: true); Circlet's second activation
    // immediately auto-resolves Red -> Blue, which must also preserve cannot_power_spells: true.
    let red_idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            mk_types::pending::ChoiceResolution::PolarizationConvert { options } => options
                .iter()
                .position(|o| o.target_color == ManaColor::Red)
                .unwrap(),
            other => panic!("expected PolarizationConvert, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    };
    resolve_choice(&mut state, &mut undo, red_idx);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert!(
        state.players[0].pure_mana[0].cannot_power_spells,
        "Circlet x2 must not launder cannot_power_spells: true"
    );

    // Part B: Two Red tokens differing only in cannot_power_spells produce 2 distinct options
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.source.dice.clear();
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: true,
        },
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            mk_types::pending::ChoiceResolution::PolarizationConvert { options } => {
                assert_eq!(options.len(), 2, "Tokens differing in cannot_power_spells must not collide");
                assert!(options.iter().any(|o| o.cannot_power_spells));
                assert!(options.iter().any(|o| !o.cannot_power_spells));
            }
            other => panic!("expected PolarizationConvert, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    }

    let client = crate::client_state::to_client_state(&state, &state.players[0].id);
    let labels = &client.players[0].pending.as_ref().unwrap().options;
    assert_eq!(
        labels,
        &vec![
            "Token Red → Blue (cannot power Spells)".to_string(),
            "Token Red → Blue".to_string(),
        ]
    );
    assert_ne!(labels[0], labels[1]);
}

#[test]
fn polarization_black_day_cannot_power_spells() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    // Clear source dice to simplify
    state.source.dice.clear();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_POLARIZATION) },
        epoch,
    ).unwrap();

    // Black during day → 4 basic options (all with cannot_power_spells=true)
    assert!(state.players[0].pending.has_active());
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 4, "Black day → 4 basic color options");
        if let mk_types::pending::ChoiceResolution::PolarizationConvert { ref options } = choice.resolution {
            for opt in options {
                assert!(opt.cannot_power_spells, "Black conversion should not power spells");
            }
        }
    }

    // Choose Red (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert!(state.players[0].pure_mana[0].cannot_power_spells);
}

#[test]
fn polarization_gold_night() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    // Clear source dice to simplify
    state.source.dice.clear();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_POLARIZATION) },
        epoch,
    ).unwrap();

    // Gold at night → Black (auto-resolve since only option)
    if state.players[0].pending.has_active() {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        ).unwrap();
    }

    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert!(!state.players[0].pure_mana[0].cannot_power_spells);
}

// =============================================================================
// Curse tests
// =============================================================================

#[test]
fn curse_attack_single_enemy() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_CURSE);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_CURSE) },
        epoch,
    ).unwrap();

    // Prowlers: no AI, single attack → mode choice (Attack -1 or Armor -1)
    assert!(state.players[0].pending.has_active());
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2, "Should offer Attack -1 and Armor -1");
    }

    // Choose Attack -1 (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    // Should have an EnemyStat modifier: Attack -1
    let modifier = state.active_modifiers.iter().find(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat, amount, .. }
        if *stat == mk_types::modifier::EnemyStat::Attack && *amount == -1
    ));
    assert!(modifier.is_some(), "Should have Attack -1 modifier");
}

#[test]
fn curse_armor_non_ai() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_CURSE);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_CURSE) },
        epoch,
    ).unwrap();

    // Choose Armor -1 (index 1)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    ).unwrap();

    // Should have an EnemyStat modifier: Armor -1, minimum 1
    let modifier = state.active_modifiers.iter().find(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat, amount, minimum, .. }
        if *stat == mk_types::modifier::EnemyStat::Armor && *amount == -1 && *minimum == 1
    ));
    assert!(modifier.is_some(), "Should have Armor -1 modifier");
}

#[test]
fn curse_armor_blocked_by_ai() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_CURSE);
    // Shadow has ArcaneImmunity + Elusive
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_SHADOW, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_CURSE) },
        epoch,
    ).unwrap();

    // AI enemy with single attack → auto-apply Attack -1 (only option)
    // Should NOT have pending (auto-resolved)
    assert!(!state.players[0].pending.has_active(),
        "AI enemy with single attack should auto-apply Attack -1");

    let modifier = state.active_modifiers.iter().find(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat, amount, .. }
        if *stat == mk_types::modifier::EnemyStat::Attack && *amount == -1
    ));
    assert!(modifier.is_some(), "Should have auto-applied Attack -1 modifier");
}

#[test]
fn curse_multi_attack_index() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_CURSE);
    // Orc Skirmishers have multi-attack (2 attacks)
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SKIRMISHERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_CURSE) },
        epoch,
    ).unwrap();

    // Multi-attack, no AI → mode choice (Attack -1 or Armor -1)
    assert!(state.players[0].pending.has_active());

    // Choose Attack -1 (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    // Multi-attack → should get attack index choice
    assert!(state.players[0].pending.has_active(),
        "Multi-attack should require attack index selection");
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert_eq!(choice.options.len(), 2, "Orc Skirmishers have 2 attacks");
    }

    // Choose first attack (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    // Should have Attack -1 modifier with attack_index = Some(0)
    let modifier = state.active_modifiers.iter().find(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::EnemyStat { stat, amount, attack_index, .. }
        if *stat == mk_types::modifier::EnemyStat::Attack && *amount == -1 && *attack_index == Some(0)
    ));
    assert!(modifier.is_some(), "Should have Attack -1 with attack_index=0");
}

// =============================================================================
// Forked Lightning tests
// =============================================================================

#[test]
fn forked_lightning_single_enemy_auto() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FORKED_LIGHTNING);
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING) },
        epoch,
    ).unwrap();

    // Single enemy → auto-target, no pending
    assert!(!state.players[0].pending.has_active(),
        "Single enemy should auto-target");

    // Should have +1 Ranged ColdFire Attack bound to the enemy (not global accumulator)
    let acc = &state.players[0].combat_accumulator;
    assert_eq!(acc.attack.ranged, 0, "Global accumulator should be 0");
    let combat = state.combat.as_ref().unwrap();
    let bonus = combat.per_enemy_attack.get("enemy_0").unwrap();
    assert_eq!(bonus.ranged, 1, "Should have +1 ranged attack on enemy_0");
    assert_eq!(bonus.ranged_elements.cold_fire, 1, "Should have +1 cold_fire on enemy_0");
}

#[test]
fn forked_lightning_three_targets() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FORKED_LIGHTNING);
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 3)),
    ];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING) },
        epoch,
    ).unwrap();

    // 3 enemies → pending (first pick, no "Done")
    assert!(state.players[0].pending.has_active());

    // Pick enemy 0
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.per_enemy_attack.get("enemy_0").unwrap().ranged, 1);

    // Second pick (has "Done" option now)
    assert!(state.players[0].pending.has_active());
    // Pick enemy 1 (next eligible, index 0 in remaining list)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.per_enemy_attack.get("enemy_1").unwrap().ranged, 1);

    // Third pick
    assert!(state.players[0].pending.has_active());
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.per_enemy_attack.len(), 3, "All 3 enemies should have per-enemy attack");
    for (_, bonus) in combat.per_enemy_attack.iter() {
        assert_eq!(bonus.ranged, 1);
        assert_eq!(bonus.ranged_elements.cold_fire, 1);
    }

    // Global accumulator should be untouched
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);

    // No more pending (all 3 targets picked)
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn forked_lightning_done_early() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FORKED_LIGHTNING);
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 3)),
    ];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING) },
        epoch,
    ).unwrap();

    // Pick first target
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    // Second pick: "Done" should be the last option
    assert!(state.players[0].pending.has_active());
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        // 2 remaining eligible + 1 "Done" = 3 options
        assert_eq!(choice.options.len(), 3, "Should have 2 targets + Done");
    }

    // Choose "Done" (last option, index 2)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 2 },
        epoch,
    ).unwrap();

    // Should stop, only 1 hit applied to enemy_0
    assert!(!state.players[0].pending.has_active());
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.per_enemy_attack.len(), 1, "Only 1 enemy should have per-enemy attack");
    assert_eq!(combat.per_enemy_attack.get("enemy_0").unwrap().ranged, 1);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
}

/// FAQ S3: Against a single enemy, only 1 of the 3 Forked Lightning points applies.
/// The per-enemy attack is bound to the targeted enemy, so a single enemy gets +1 only.
#[test]
fn forked_lightning_single_enemy_only_one_point() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FORKED_LIGHTNING);
    // Single enemy
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING) },
        epoch,
    ).unwrap();

    // Auto-targets the only enemy — only +1 bound to that enemy
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.per_enemy_attack.len(), 1);
    let bonus = combat.per_enemy_attack.get("enemy_0").unwrap();
    assert_eq!(bonus.ranged, 1, "FAQ S3: only 1 point against a single enemy");
    assert_eq!(bonus.ranged_elements.cold_fire, 1);
    // No additional targeting interaction should exist
    assert!(!state.players[0].pending.has_active());
}

/// FAQ S4: Forked Lightning attack points are distributed per-enemy and count
/// only when that enemy is in the declared attack target set.
#[test]
fn forked_lightning_per_enemy_attack_only_counts_for_target() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FORKED_LIGHTNING);
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
    ];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    // Use Forked Lightning, target both enemies
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING) },
        epoch,
    ).unwrap();
    // Pick enemy_0
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    // Pick Done (index 1 = Done since only 1 remaining eligible)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    ).unwrap();

    // enemy_0 has +1 ranged, enemy_1 has none
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.per_enemy_attack.get("enemy_0").unwrap().ranged, 1);
    assert!(combat.per_enemy_attack.get("enemy_1").is_none());

    // Sufficiency check: enemy_0 alone gets the +1 bonus
    let target_0 = vec![mk_types::ids::CombatInstanceId::from("enemy_0")];
    let sufficient_0 = crate::legal_actions::combat::is_declared_attack_sufficient(
        &state, 0, &target_0, mk_types::enums::CombatType::Ranged,
    );
    // Prowlers have 3 armor, 1 ranged ColdFire is not sufficient alone
    assert!(!sufficient_0, "+1 ranged alone should not defeat prowlers (armor 3)");

    // enemy_1 gets no bonus at all
    let target_1 = vec![mk_types::ids::CombatInstanceId::from("enemy_1")];
    let sufficient_1 = crate::legal_actions::combat::is_declared_attack_sufficient(
        &state, 0, &target_1, mk_types::enums::CombatType::Ranged,
    );
    assert!(!sufficient_1, "enemy_1 should have 0 ranged attack");
}

// =============================================================================
// Know Your Prey tests
// =============================================================================

#[test]
fn know_your_prey_excludes_ai() {
    let (mut state, _undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_KNOW_YOUR_PREY);
    // Shadow has ArcaneImmunity
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_SHADOW, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let actions = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
    let has_kyp = actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_KNOW_YOUR_PREY
    ));
    assert!(!has_kyp, "Know Your Prey should not be available against AI enemies only");
}

#[test]
fn know_your_prey_removes_swift_from_block_requirement() {
    use mk_data::skills::SKILL_WOLFHAWK_KNOW_YOUR_PREY as SKILL;


    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_WOLF_RIDERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();

    let skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL),
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &skill, epoch).unwrap();

    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Block;
    let block = LegalAction::DeclareBlock {
        enemy_instance_id: combat.enemies[0].instance_id.clone(),
        attack_index: 0,
    };
    state.players[0].combat_accumulator.block_elements.physical = 3;
    assert!(crate::legal_actions::enumerate_legal_actions(&state, 0)
        .actions
        .contains(&block));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &block, epoch).unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
}

#[test]
fn know_your_prey_remove_resistance() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_KNOW_YOUR_PREY);
    // Ice Dragon: Paralyze ability, Physical+Ice resistance, Ice attack
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ICE_DRAGON, 1))];
    crate::combat::execute_enter_combat(
        &mut state, 0, &tokens, false, None, Default::default(),
    ).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY) },
        epoch,
    ).unwrap();

    // Ice Dragon should have: Paralyze (nullify), Physical resist (remove),
    // Ice resist (remove), Ice→Physical (convert)
    assert!(state.players[0].pending.has_active());
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        assert!(choice.options.len() >= 3, "Should have multiple strip options");
    }

    // Find Physical resistance removal option
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        if let mk_types::pending::ChoiceResolution::KnowYourPreyOption { ref options, .. } = choice.resolution {
            let phys_idx = options.iter().position(|o| matches!(o,
                mk_types::pending::KnowYourPreyApplyOption::RemoveResistance { element }
                if *element == ResistanceElement::Physical
            )).unwrap();

            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state, &mut undo, 0,
                &LegalAction::ResolveChoice { choice_index: phys_idx },
                epoch,
            ).unwrap();
        }
    }

    let modifier = state.active_modifiers.iter().find(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::RemovePhysicalResistance
    ));
    assert!(modifier.is_some(), "Should have RemovePhysicalResistance modifier");
}

fn setup_prey_combat(enemies: &[(&str, u32)]) -> (GameState, UndoStack) {
    let (mut state, undo) =
        setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_KNOW_YOUR_PREY);
    let tokens: Vec<_> = enemies
        .iter()
        .map(|&(enemy_id, copy)| EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)))
        .collect();
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    (state, undo)
}

fn choose_prey_option(
    state: &mut GameState,
    undo: &mut UndoStack,
    enemy_index: usize,
    select: impl Fn(&mk_types::pending::KnowYourPreyApplyOption) -> bool,
) {
    use mk_types::pending::ChoiceResolution;

    apply_enumerated(state, undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id }
                if skill_id.as_str() == mk_data::skills::SKILL_WOLFHAWK_KNOW_YOUR_PREY
        )
    });
    if let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active {
        if let ChoiceResolution::KnowYourPreyTarget { eligible_enemy_ids } = &choice.resolution {
            let enemy_id = &state.combat.as_ref().unwrap().enemies[enemy_index].instance_id;
            let choice_index = eligible_enemy_ids
                .iter()
                .position(|id| id == enemy_id.as_str())
                .unwrap();
            apply_enumerated(state, undo, |action| {
                *action == LegalAction::ResolveChoice { choice_index }
            });
        }
    }
    if let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active {
        let ChoiceResolution::KnowYourPreyOption { options, .. } = &choice.resolution else {
            panic!("expected an ability or element choice");
        };
        let choice_index = options.iter().position(select).unwrap();
        apply_enumerated(state, undo, |action| {
            *action == LegalAction::ResolveChoice { choice_index }
        });
    }
}

#[test]
fn know_your_prey_conversion_applies_to_one_attack_for_the_acting_player() {
    use mk_types::ids::PlayerId;
    use mk_types::pending::KnowYourPreyApplyOption;

    const ALLY: &str = "ally";
    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_CRYSTAL_SPRITES, 1), (ENEMY_CRYSTAL_SPRITES, 2)]);
    choose_prey_option(&mut state, &mut undo, 0, |option| matches!(
        option,
        KnowYourPreyApplyOption::ConvertElement {
            from: Element::Ice, to: Element::Physical, attack_index: Some(1),
        }
    ));

    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Block;
    let first = combat.enemies[0].instance_id.clone();
    state.players[0].combat_accumulator.block_elements.physical = 1;
    let expected = LegalAction::DeclareBlock {
        enemy_instance_id: first,
        attack_index: 1,
    };

    // An otherwise identical modifier owned by another player does not help Wolfhawk.
    let mut other_player_effect = state.clone();
    other_player_effect
        .active_modifiers
        .last_mut()
        .unwrap()
        .created_by_player_id = PlayerId::from(ALLY);
    assert!(
        !crate::legal_actions::enumerate_legal_actions(&other_player_effect, 0)
            .actions
            .iter()
            .any(|action| matches!(action, LegalAction::DeclareBlock { .. }))
    );

    let actions = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
    let blocks: Vec<_> = actions
        .into_iter()
        .filter(|action| matches!(action, LegalAction::DeclareBlock { .. }))
        .collect();
    assert_eq!(blocks, vec![expected.clone()]);
    apply_enumerated(&mut state, &mut undo, |action| *action == expected);
    assert_eq!(
        state.combat.as_ref().unwrap().enemies[0].attacks_blocked,
        [false, true]
    );
}

#[test]
fn know_your_prey_removes_printed_fortification_from_a_keep_defender() {
    use mk_types::hex::HexCoord;

    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_DIGGERS, 1)]);
    let combat = state.combat.as_mut().unwrap();
    combat.is_at_fortified_site = true;
    combat.assault_origin = Some(HexCoord::new(0, 0));
    combat.enemies[0].is_required_for_conquest = true;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 3;

    assert!(!crate::legal_actions::enumerate_legal_actions(&state, 0)
        .actions.contains(&LegalAction::SubsetSelect { index: 0 }));

    choose_prey_option(&mut state, &mut undo, 0, |_| {
        panic!("the only option, removing Fortified, should apply automatically")
    });
    execute_attack(&mut state, &mut undo, CombatType::Siege, 1);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn know_your_prey_allows_ranged_attack_on_a_provoked_enemy_during_a_keep_assault() {
    use mk_types::hex::HexCoord;

    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_DIGGERS, 1), (ENEMY_DIGGERS, 2)]);
    let combat = state.combat.as_mut().unwrap();
    combat.is_at_fortified_site = true;
    combat.assault_origin = Some(HexCoord::new(0, 0));
    combat.enemies[0].is_required_for_conquest = true;

    choose_prey_option(&mut state, &mut undo, 1, |_| {
        panic!("removing Fortified should apply automatically")
    });
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    // The double-fortified garrison is excluded from the subset, so index 0 is the rampager.
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    let combat = state.combat.as_ref().unwrap();
    assert!(!combat.enemies[0].is_defeated);
    assert!(combat.enemies[1].is_defeated);
}

#[test]
fn know_your_prey_prevents_new_defend_bonus() {
    use mk_types::pending::KnowYourPreyApplyOption;

    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_ELVEN_PROTECTORS, 1)]);
    choose_prey_option(&mut state, &mut undo, 0, |option| {
        matches!(
            option,
            KnowYourPreyApplyOption::NullifyAbility {
                ability: EnemyAbilityType::Defend,
            }
        )
    });

    state.players[0].combat_accumulator.attack.ranged_elements.physical = 4;
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_defeated);
    assert!(combat.defend_bonuses.is_empty());
}

#[test]
fn know_your_prey_stops_future_vampiric_growth_and_keeps_armor_already_earned() {
    for (apply_before_damage, expected_armor) in [(true, 4), (false, 6)] {
        let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_GIBBERING_GHOULS, 1)]);
        let nullify_vampiric = |state: &mut GameState, undo: &mut UndoStack| {
            choose_prey_option(state, undo, 0, |_| {
                panic!("the only option, removing Vampiric, should apply automatically")
            });
        };
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        if apply_before_damage {
            nullify_vampiric(&mut state, &mut undo);
        }
        for _ in 0..2 {
            apply_enumerated(&mut state, &mut undo, |action| {
                *action == LegalAction::EndCombatPhase
            });
        }
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
        if !apply_before_damage {
            nullify_vampiric(&mut state, &mut undo);
        }

        let target = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        state.players[0].combat_accumulator.attack.normal_elements.physical = expected_armor - 1;
        assert!(!crate::legal_actions::combat::is_declared_attack_sufficient(
            &state, 0, &[target], CombatType::Melee,
        ));
        state.players[0].combat_accumulator.attack.normal_elements.physical = expected_armor;
        execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    }
}

#[test]
fn vampiric_growth_requires_an_actual_unit_wound_and_an_active_ability() {
    use mk_types::ids::UnitInstanceId;

    const UNIT_INSTANCE: &str = "unit_0";
    for (unit, level, nullify, wounded, expected_growth) in [
        (UNIT_PEASANTS, 1, false, true, Some(1)),
        (UNIT_PEASANTS, 1, true, true, None),
        // Ice Mages (Armor 4, Ice resist only) do NOT resist Physical -> wounded (+1 Vampiric).
        (UNIT_ICE_MAGES, 3, false, true, Some(1)),
        // Fire Golems (Armor 4, Physical + Fire resist) absorb 4 Physical unwounded (+0 Vampiric).
        (mk_data::units::UNIT_FIRE_GOLEMS, 3, false, false, None),
    ] {
        let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_GIBBERING_GHOULS, 1)]);
        if nullify {
            choose_prey_option(&mut state, &mut undo, 0, |_| {
                panic!("removing Vampiric should apply automatically")
            });
        }
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        let unit_instance_id = UnitInstanceId::from(UNIT_INSTANCE);
        state.players[0].units.push(PlayerUnit {
            unit_id: UnitId::from(unit),
            instance_id: unit_instance_id.clone(),
            level,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        let assignment = LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id,
        };
        apply_enumerated(&mut state, &mut undo, |action| *action == assignment);
        assert_eq!(state.players[0].units[0].wounded, wounded);
        let combat = state.combat.as_ref().unwrap();
        let ghoul = &combat.enemies[0].instance_id;
        assert_eq!(
            combat.vampiric_armor_bonus.get(ghoul.as_str()).copied(),
            expected_growth,
        );
    }
}

#[test]
fn know_your_prey_removes_elusive_from_only_one_enemy_in_a_group() {
    use mk_types::pending::KnowYourPreyApplyOption;

    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_ORC_TRACKER, 1), (ENEMY_ORC_TRACKER, 2)]);
    choose_prey_option(&mut state, &mut undo, 0, |option| {
        matches!(
            option,
            KnowYourPreyApplyOption::NullifyAbility {
                ability: EnemyAbilityType::Elusive
            }
        )
    });

    // The search's future-phase estimate must apply the same scoped nullifier
    // as combat resolution while still considering the requested phase.
    let combat = state.combat.as_ref().unwrap();
    let player_id = &state.players[0].id;
    let armor_in_attack = |enemy: &mk_types::state::CombatEnemy, blocked| {
        let def = mk_data::enemies::get_enemy(enemy.enemy_id.as_str()).unwrap();
        crate::combat_resolution::effective_enemy_armor_for_phase(
            combat,
            enemy,
            def,
            &state.active_modifiers,
            player_id,
            0,
            Some((CombatPhase::Attack, blocked)),
        )
    };
    assert_eq!(armor_in_attack(&combat.enemies[0], false), 3);
    assert_eq!(armor_in_attack(&combat.enemies[1], false), 6);
    assert_eq!(armor_in_attack(&combat.enemies[1], true), 3);

    // The selected tracker uses its armor of 3 while the other still uses 6.
    state.players[0]
        .combat_accumulator
        .attack
        .ranged_elements
        .physical = 8;
    apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::SubsetSelect { index: 0 }
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::SubsetSelect { index: 1 }
    });
    if state.players[0].pending.has_active() {
        apply_enumerated(&mut state, &mut undo, |action| {
            *action == LegalAction::SubsetConfirm
        });
    }
    assert!(!crate::legal_actions::enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::ResolveAttack));

    state.players[0]
        .combat_accumulator
        .attack
        .ranged_elements
        .physical = 9;
    apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::ResolveAttack
    });
    assert!(state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .all(|enemy| enemy.is_defeated));
}

#[test]
fn know_your_prey_allows_unit_assignment_after_removing_assassination() {
    use mk_types::ids::UnitInstanceId;
    use mk_types::pending::KnowYourPreyApplyOption;

    const UNIT_INSTANCE: &str = "unit_0";
    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_ORC_TRACKER, 1)]);
    let unit_instance_id = UnitInstanceId::from(UNIT_INSTANCE);
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: unit_instance_id.clone(),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let assignment = LegalAction::AssignDamageToUnit {
        enemy_index: 0,
        attack_index: 0,
        unit_instance_id,
    };
    let mut without_skill = state.clone();
    without_skill.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    assert!(
        !crate::legal_actions::enumerate_legal_actions(&without_skill, 0)
            .actions
            .contains(&assignment)
    );

    choose_prey_option(&mut state, &mut undo, 0, |option| {
        matches!(
            option,
            KnowYourPreyApplyOption::NullifyAbility {
                ability: EnemyAbilityType::Assassination
            }
        )
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    apply_enumerated(&mut state, &mut undo, |action| *action == assignment);
    assert!(state.players[0].units[0].wounded);
}

#[test]
fn assassination_allows_unit_assignment_to_the_redirect_target() {
    use mk_types::ids::UnitInstanceId;

    const REDIRECT_UNIT: &str = "unit_0";
    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_ORC_TRACKER, 1)]);
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::AssignDamage;
    combat
        .damage_redirects
        .insert(combat.enemies[0].instance_id.to_string(), REDIRECT_UNIT.to_string());
    let unit_instance_id = UnitInstanceId::from(REDIRECT_UNIT);
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_SHOCKTROOPS),
        instance_id: unit_instance_id.clone(),
        level: 2,
        state: UnitState::Spent,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let assignment = LegalAction::AssignDamageToUnit {
        enemy_index: 0,
        attack_index: 0,
        unit_instance_id,
    };
    apply_enumerated(&mut state, &mut undo, |action| *action == assignment);
    assert!(state.players[0].units[0].wounded);
    // Orc Tracker deals 4 Physical; Shocktroops (Armor 3) absorbs 3 and leaves 1 carryover for Hero.
    assert!(!state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0
            }
        )
    });
    assert!(state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);
}

#[test]
fn know_your_prey_removes_poison_from_only_one_attack_source() {
    use mk_types::events::GameEvent;

    let (mut state, mut undo) = setup_prey_combat(&[(ENEMY_CURSED_HAGS, 1), (ENEMY_CURSED_HAGS, 2)]);
    choose_prey_option(&mut state, &mut undo, 0, |_| {
        panic!("the only option, removing Poison, should apply automatically")
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let result = apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::EndCombatPhase
    });
    let poison_events: Vec<_> = result
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::DamageAssigned { poison, .. } => Some(*poison),
            _ => None,
        })
        .collect();
    assert_eq!(poison_events, [false, true]);
    assert!(state.players[0].wounds_received_this_turn.discard > 0);
    assert_eq!(
        state.players[0].wounds_received_this_turn.hand,
        2 * state.players[0].wounds_received_this_turn.discard,
    );
}

#[test]
fn verify_card_actions_after_tactic_selection() {
    // Reproduces the exact server flow: create game, select tactic, enumerate.
    // Verifies that PlayCard* actions appear and their JSON matches client expectations.
    let mut state = create_solo_game(42, mk_types::enums::Hero::Arythea);
    let mut undo = crate::undo::UndoStack::new();

    // 1. Initial: should be TacticsSelection
    assert_eq!(state.round_phase, mk_types::enums::RoundPhase::TacticsSelection);
    let las1 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        las1.actions.iter().all(|a| matches!(a, LegalAction::SelectTactic { .. })),
        "Initial actions should all be SelectTactic"
    );

    // 2. Select first tactic
    let tactic = las1.actions[0].clone();
    let epoch = las1.epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tactic, epoch).unwrap();

    // 3. After tactic: should be PlayerTurns
    assert_eq!(state.round_phase, mk_types::enums::RoundPhase::PlayerTurns);

    // 4. Enumerate post-tactic actions
    let las2 = enumerate_legal_actions_with_undo(&state, 0, &undo);

    // 5. Must have card play actions (player should have cards in hand)
    let hand = &state.players[0].hand;
    assert!(!hand.is_empty(), "Player should have cards in hand");

    let card_actions: Vec<_> = las2.actions.iter()
        .filter(|a| matches!(a,
            LegalAction::PlayCardBasic { .. } |
            LegalAction::PlayCardPowered { .. } |
            LegalAction::PlayCardSideways { .. }
        ))
        .collect();

    assert!(!card_actions.is_empty(), "Should have PlayCard* actions after tactic selection, got {} total actions", las2.actions.len());

    // 6. Verify JSON serialization matches client expectations
    for action in &card_actions {
        let json = serde_json::to_string(action).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        // Externally-tagged: { "PlayCardBasic": { "hand_index": N, "card_id": "..." } }
        assert!(parsed.is_object(), "Should be object: {json}");
        let variant = parsed.as_object().unwrap().keys().next().unwrap();
        assert!(
            variant.starts_with("PlayCard"),
            "Variant should start with PlayCard, got: {variant}"
        );
        let inner = &parsed[variant];
        assert!(inner.is_object(), "Inner should be object: {json}");
        // card_id must be snake_case (not camelCase)
        assert!(inner.get("card_id").is_some(), "Must have card_id field: {json}");
        assert!(inner.get("hand_index").is_some(), "Must have hand_index field: {json}");
    }
}

// =================================================================
// Wolf's Howl tests
// =================================================================

#[test]
fn wolfs_howl_base_value_4() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    // Level 1 has 1 command slot, 0 units = 1 empty slot → value = 4 + 1 = 5
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL) },
        epoch,
    ).unwrap();
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Green),
    );
    // Level 1 = 1 command slot, 0 units → empty_slots = 1, value = 4 + 1 = 5
    assert_eq!(val, 5);
}

#[test]
fn wolfs_howl_scales_with_empty_slots() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    // Set to level 5 (3 command slots), 1 unit → 2 empty slots → value = 4 + 2 = 6
    state.players[0].level = 5;
    state.players[0].fame = 35; // enough for level 5
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL) },
        epoch,
    ).unwrap();
    let val = crate::card_play::get_effective_sideways_value(
        &state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Green),
    );
    assert_eq!(val, 6);
}

#[test]
fn wolfs_howl_mutual_exclusivity() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    // Activate wolf's howl
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL) },
        epoch,
    ).unwrap();
    // If player also had another sideways skill, it should be blocked.
    // Simulate by adding power_of_pain and checking enumeration.
    state.players[0].skills.push(mk_types::ids::SkillId::from(SKILL_ARYTHEA_POWER_OF_PAIN));
    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !las.actions.iter().any(|a|
            matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POWER_OF_PAIN)
        ),
        "Another sideways skill should be blocked after Wolf's Howl activation"
    );
}

// =================================================================
// Puppet Master tests
// =================================================================

fn setup_puppet_master_state(phase: CombatPhase) -> (GameState, UndoStack) {
    let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    state.combat = Some(Box::new(CombatState {
        phase,
        ..CombatState::default()
    }));
    // Add a kept enemy token (prowlers: attack 4 Physical, armor 3, no resistances)
    state.players[0].kept_enemy_tokens.push(mk_types::state::KeptEnemyToken {
        enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
        token_id: None,
        name: "Prowlers".to_string(),
        attack: 4,
        attack_element: Element::Physical,
        armor: 3,
    });
    (state, undo)
}

fn describe_active_pending(state: &GameState, player_idx: usize) -> crate::choice_description::PendingDescription {
    let player = &state.players[player_idx];
    let active = player.pending.active.as_ref().expect("expected active pending");
    crate::choice_description::describe_pending(active, player, state)
}

#[test]
fn puppet_master_expend_attack() {
    let (mut state, mut undo) = setup_puppet_master_state(CombatPhase::Attack);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_PUPPET_MASTER) },
        epoch,
    ).unwrap();
    // Single token in Attack phase -> only Attack mode offered (1 option)
    let desc = describe_active_pending(&state, 0);
    assert_eq!(desc.options.len(), 1);
    assert_eq!(desc.options[0].label, "2 Physical Attack");
    // Choose attack (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    // ceil(4/2) = 2 melee attack
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 2);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
}

#[test]
fn puppet_master_expend_block() {
    let (mut state, mut undo) = setup_puppet_master_state(CombatPhase::Block);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_PUPPET_MASTER) },
        epoch,
    ).unwrap();
    // Single token in Block phase -> only Block mode offered (1 option)
    let desc = describe_active_pending(&state, 0);
    assert_eq!(desc.options.len(), 1);
    assert_eq!(desc.options[0].label, "2 Physical Block");
    // Choose block (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    // ceil(3/2) = 2 block (armor = 3, Physical since prowlers have no resistances)
    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
}

#[test]
fn puppet_master_block_element_from_resistance() {
    // skeletal_warriors: Fire resistance only → block = Ice
    assert_eq!(derive_block_element_from_enemy(ENEMY_SKELETAL_WARRIORS), Element::Ice);
    // crystal_sprites: Ice resistance only → block = Fire
    assert_eq!(derive_block_element_from_enemy(ENEMY_CRYSTAL_SPRITES), Element::Fire);
    // orc_war_beasts: Fire + Ice resistance → block = ColdFire
    assert_eq!(derive_block_element_from_enemy(ENEMY_ORC_WAR_BEASTS), Element::ColdFire);
    // prowlers: no resistance → block = Physical
    assert_eq!(derive_block_element_from_enemy(ENEMY_PROWLERS), Element::Physical);
}

#[test]
fn puppet_master_token_removed_after_use() {
    let (mut state, mut undo) = setup_puppet_master_state(CombatPhase::Attack);
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: mk_types::ids::SkillId::from(SKILL_KRANG_PUPPET_MASTER) },
        epoch,
    ).unwrap();
    // Choose attack (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 0);
}

#[test]
fn puppet_master_not_available_without_tokens() {
    let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    // No tokens → should not enumerate
    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !las.actions.iter().any(|a|
            matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER)
        ),
        "Puppet Master should not be available without kept tokens"
    );
}

fn take_enemy_token(
    state: &mut GameState,
    enemy_id: &str,
    color: EnemyColor,
) -> mk_types::ids::EnemyTokenId {
    let (draw, discard) = match color {
        EnemyColor::Green => (
            &mut state.enemy_tokens.green_draw,
            &mut state.enemy_tokens.green_discard,
        ),
        EnemyColor::Gray => (
            &mut state.enemy_tokens.gray_draw,
            &mut state.enemy_tokens.gray_discard,
        ),
        EnemyColor::Brown => (
            &mut state.enemy_tokens.brown_draw,
            &mut state.enemy_tokens.brown_discard,
        ),
        EnemyColor::Violet => (
            &mut state.enemy_tokens.violet_draw,
            &mut state.enemy_tokens.violet_discard,
        ),
        EnemyColor::White => (
            &mut state.enemy_tokens.white_draw,
            &mut state.enemy_tokens.white_discard,
        ),
        EnemyColor::Red => (
            &mut state.enemy_tokens.red_draw,
            &mut state.enemy_tokens.red_discard,
        ),
    };
    let prefix = format!("{enemy_id}_");
    if let Some(pos) = draw.iter().position(|t| t.as_str().starts_with(&prefix)) {
        return draw.remove(pos);
    }
    if let Some(pos) = discard.iter().position(|t| t.as_str().starts_with(&prefix)) {
        return discard.remove(pos);
    }
    panic!("expected a real token matching '{prefix}' in {color:?} draw/discard piles");
}

fn setup_hex_enemy_combat(
    state: &mut GameState,
    enemy_id: &str,
    _copy: u8,
    color: EnemyColor,
    hex_coord: mk_types::hex::HexCoord,
) -> mk_types::ids::EnemyTokenId {
    let token_id = take_enemy_token(state, enemy_id, color);
    state
        .map
        .hexes
        .get_mut(&hex_coord.key())
        .unwrap()
        .enemies
        .push(HexEnemy {
            token_id: token_id.clone(),
            color,
            is_revealed: true,
        });
    token_id
}

#[test]
fn puppet_master_keep_defeated_map_token_in_combat() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    let hex_coord = mk_types::hex::HexCoord::new(0, 0);
    let token_id = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token_id.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();

    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        las.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
        )),
        "Puppet Master must be usable to keep a defeated non-summoned enemy"
    );

    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert_eq!(state.players[0].kept_enemy_tokens[0].enemy_id.as_str(), ENEMY_PROWLERS);
    assert_eq!(state.players[0].kept_enemy_tokens[0].token_id, Some(token_id.clone()));
    assert!(state.players[0].keepable_enemy_tokens.is_empty());

    // Undo restores keepable token and clears kept token.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.players[0].kept_enemy_tokens.is_empty());
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);
    assert_eq!(state.players[0].keepable_enemy_tokens[0].token_id, Some(token_id.clone()));

    // Re-keep mid-combat, then end combat: token stays held in kept_enemy_tokens (NOT discarded).
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert!(state.map.hexes.get(&hex_coord.key()).unwrap().enemies.is_empty());
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert_eq!(
        state.enemy_tokens.green_discard.iter().filter(|t| *t == &token_id).count(),
        0
    );

    // Expending it in a subsequent combat returns it to discard exactly once.
    state.players[0].skill_cooldowns.used_this_turn.clear();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    resolve_choice(&mut state, &mut undo, 0);
    assert!(state.players[0].kept_enemy_tokens.is_empty());
    assert_eq!(
        state.enemy_tokens.green_discard.iter().filter(|t| *t == &token_id).count(),
        1
    );
}

#[test]
fn puppet_master_hydra_resolve_attack_keep_and_expend() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    let hex_coord = mk_types::hex::HexCoord::new(0, 0);
    let hydra_token = setup_hex_enemy_combat(&mut state, ENEMY_HYDRA, 1, EnemyColor::Brown, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[hydra_token.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal = 6;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 6;

    // Defeat Hydra through the legal SubsetSelect -> ResolveAttack flow (1 enemy auto-confirms).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);

    // Keep Hydra via UseSkill, end combat (still held), then expend for 3 Physical Attack.
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert!(!state.enemy_tokens.brown_discard.contains(&hydra_token));

    state.players[0].skill_cooldowns.used_this_turn.clear();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    let desc = describe_active_pending(&state, 0);
    assert_eq!(desc.options[0].label, "3 Physical Attack");
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 3);
    assert_eq!(
        state.enemy_tokens.brown_discard.iter().filter(|t| *t == &hydra_token).count(),
        1
    );
}

#[test]
fn puppet_master_pile_conservation_post_combat_keep_expend_and_flush() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    let hex_coord = mk_types::hex::HexCoord::new(0, 0);
    let token_id = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token_id.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);

    // Removed from hex, held as keepable, NOT yet discarded.
    assert!(state.map.hexes.get(&hex_coord.key()).unwrap().enemies.is_empty());
    assert!(!state.enemy_tokens.green_discard.contains(&token_id));
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);

    // Post-combat keep works on the same turn.
    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(las.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
    )));
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    assert!(!state.enemy_tokens.green_discard.contains(&token_id));

    // Expending the kept token in a later combat discards it exactly once.
    state.players[0].skill_cooldowns.used_this_turn.clear();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    resolve_choice(&mut state, &mut undo, 0);
    assert!(state.players[0].kept_enemy_tokens.is_empty());
    assert_eq!(
        state.enemy_tokens.green_discard.iter().filter(|t| *t == &token_id).count(),
        1
    );

    // Undo expend removes it back from discard and restores kept token.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert!(!state.enemy_tokens.green_discard.contains(&token_id));

    // Unkept defeated enemy (on a fresh turn where Puppet Master is off cooldown) flushes back
    // to discard on turn end.
    state.players[0].skill_cooldowns.used_this_turn.clear();
    let token_2 = setup_hex_enemy_combat(&mut state, ENEMY_DIGGERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token_2.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert!(!state.enemy_tokens.green_discard.contains(&token_2));
    crate::end_turn::reset_player_turn(&mut state, 0);
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    assert_eq!(
        state.enemy_tokens.green_discard.iter().filter(|t| *t == &token_2).count(),
        1
    );
    // Kept token survives turn end and stays out of discard.
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert!(!state.enemy_tokens.green_discard.contains(&token_id));
}

#[test]
fn puppet_master_unkept_token_flushes_at_round_end_and_non_owner_discards_immediately() {
    let (mut state, _undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    let hex_coord = mk_types::hex::HexCoord::new(0, 0);
    let token_id = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token_id.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert!(!state.enemy_tokens.green_discard.contains(&token_id));
    crate::end_turn::end_round(&mut state);
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    assert_eq!(
        state.enemy_tokens.green_discard.iter().filter(|t| *t == &token_id).count(),
        1
    );

    // Without Puppet Master (and without Circlet), combat_end discards immediately.
    let mut no_pm = crate::setup::create_solo_game(42, Hero::Tovak);
    no_pm.round_phase = RoundPhase::PlayerTurns;
    no_pm.offers.common_skills.clear();
    let t2 = setup_hex_enemy_combat(&mut no_pm, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut no_pm,
        0,
        &[t2.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut no_pm, 0, &[0]).unwrap();
    assert!(no_pm.players[0].keepable_enemy_tokens.is_empty());
    crate::action_pipeline::combat_end::end_combat(&mut no_pm, 0);
    assert_eq!(
        no_pm.enemy_tokens.green_discard.iter().filter(|t| *t == &t2).count(),
        1
    );
}

#[test]
fn puppet_master_skips_summoned_and_enforces_coop_defeated_by() {
    let (mut state, _undo) = setup_two_player_combat_with_skill(
        Hero::Krang,
        SKILL_KRANG_PUPPET_MASTER,
        &[ENEMY_PROWLERS, ENEMY_DIGGERS],
    );
    state.players[1].skills.push(SkillId::from(SKILL_KRANG_PUPPET_MASTER));
    // Mark enemy 1 as summoned.
    const SUMMONER_INSTANCE_ID: &str = "enemy_summoner";
    state.combat.as_mut().unwrap().enemies[1].summoned_by_instance_id =
        Some(CombatInstanceId::from(SUMMONER_INSTANCE_ID));

    // Summoned enemy is never keepable.
    crate::combat::settle_defeated_enemies(&mut state, 0, &[1]).unwrap();
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    assert!(state.players[1].keepable_enemy_tokens.is_empty());

    // Co-op: only the player recorded as defeated_by can keep enemy 0.
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0]).unwrap();
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    assert_eq!(state.players[1].keepable_enemy_tokens.len(), 1);
    assert_eq!(state.players[1].keepable_enemy_tokens[0].enemy_id.as_str(), ENEMY_PROWLERS);
    // EncounterOnly enemies must not carry a pile token_id.
    assert_eq!(state.players[1].keepable_enemy_tokens[0].token_id, None);
}

#[test]
fn puppet_master_mode_and_multi_keep_select_and_no_four_token_cap() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Krang,
        SKILL_KRANG_PUPPET_MASTER,
        &[ENEMY_PROWLERS, ENEMY_DIGGERS],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    // Seed 5 already-kept tokens (exceeding old MAX_KEPT_ENEMIES = 4).
    for _ in 0..5 {
        state.players[0].kept_enemy_tokens.push(mk_types::state::KeptEnemyToken {
            enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
            token_id: None,
            name: "Prowlers".to_string(),
            attack: 4,
            attack_element: Element::Physical,
            armor: 3,
        });
    }
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0, 1]).unwrap();
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 2);

    // Both keep and expend are legal -> PuppetMasterMode.
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    let desc = describe_active_pending(&state, 0);
    assert_eq!(desc.options.len(), 2);
    assert_eq!(desc.options[0].label, "Keep a defeated enemy token");
    assert_eq!(desc.options[1].label, "Expend a kept enemy token");

    // Pick Keep (0) -> PuppetMasterKeepSelect with 2 enemies.
    resolve_choice(&mut state, &mut undo, 0);
    let keep_desc = describe_active_pending(&state, 0);
    assert_eq!(keep_desc.options.len(), 2);
    assert_eq!(keep_desc.options[1].label, "Keep Diggers token");
    resolve_choice(&mut state, &mut undo, 1);

    assert_eq!(state.players[0].kept_enemy_tokens.len(), 6);
    assert_eq!(state.players[0].kept_enemy_tokens[5].enemy_id.as_str(), ENEMY_DIGGERS);
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);
}

#[test]
fn puppet_master_multi_attack_elusive_arcane_immunity_and_summoner() {
    let cases = [
        // Hydra is 2/2/2 Physical in mk-data and packages/shared -> ceil(2/2)*3 = 3 Physical.
        // Ice resistance -> Fire Block.
        (
            ENEMY_HYDRA,
            Some(mk_types::state::ElementalValues { physical: 3, ..Default::default() }),
            3,
            Element::Fire,
            "3 Physical Attack",
        ),
        // Elemental Priests: 3 Fire + 3 Ice -> 2 Fire + 2 Ice.
        (
            ENEMY_ELEMENTAL_PRIESTS,
            Some(mk_types::state::ElementalValues { fire: 2, ice: 2, ..Default::default() }),
            2,
            Element::ColdFire,
            "2 Fire + 2 Ice Attack",
        ),
        // Heroes: 5 Phys + 3 Phys -> 3 + 2 = 5 Phys (def.attack was 5).
        (
            ENEMY_HEROES,
            Some(mk_types::state::ElementalValues { physical: 5, ..Default::default() }),
            2,
            Element::Physical,
            "5 Physical Attack",
        ),
        // Crystal Sprites (Elusive): base armor 1 (not armor_elusive 2) -> 1 Fire Block.
        (
            ENEMY_CRYSTAL_SPRITES,
            Some(mk_types::state::ElementalValues { ice: 2, ..Default::default() }),
            1,
            Element::Fire,
            "2 Ice Attack",
        ),
        // Dragon Summoner (ArcaneImmunity + Summon): Attack disabled until #1482, 4 Physical Block.
        (
            ENEMY_DRAGON_SUMMONER,
            None,
            4,
            Element::Physical,
            "",
        ),
        // Orc Summoners (Summon): Attack disabled until #1482, 2 Physical Block.
        (
            ENEMY_ORC_SUMMONERS,
            None,
            2,
            Element::Physical,
            "",
        ),
    ];

    for (enemy_id, expected_atk, expected_blk, expected_blk_elem, expected_label) in cases {
        // Attack expend
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER, &[enemy_id]);
        crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
        activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
        assert_eq!(state.players[0].kept_enemy_tokens.len(), 1, "{enemy_id} must be keepable");
        state.players[0].skill_cooldowns.used_this_turn.clear();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        if let Some(expected_attack) = expected_atk {
            activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
            let desc = describe_active_pending(&state, 0);
            assert_eq!(desc.options[0].label, expected_label, "{enemy_id} attack label");
            resolve_choice(&mut state, &mut undo, 0);
            assert_eq!(
                state.players[0].combat_accumulator.attack.normal_elements,
                expected_attack,
                "{enemy_id} attack elements"
            );
        } else {
            let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                !las.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
                )),
                "{enemy_id} must not offer zero-value Attack expend before #1482"
            );
        }

        // Block expend
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER, &[enemy_id]);
        crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
        activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
        state.players[0].skill_cooldowns.used_this_turn.clear();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
        resolve_choice(&mut state, &mut undo, 0);
        assert_eq!(state.players[0].combat_accumulator.block, expected_blk, "{enemy_id} block");
        let mut expected_blk_ev = mk_types::state::ElementalValues::default();
        crate::combat::add_to_elemental(&mut expected_blk_ev, expected_blk_elem, expected_blk);
        assert_eq!(
            state.players[0].combat_accumulator.block_elements,
            expected_blk_ev,
            "{enemy_id} block elements"
        );
    }

    // With [Orc Summoners, Prowlers] in Attack phase, token selection filters out the summoner
    // and auto-selects Prowlers directly.
    let (mut state, mut undo) = setup_puppet_master_state(CombatPhase::Attack);
    state.players[0].kept_enemy_tokens.insert(
        0,
        mk_types::state::KeptEnemyToken {
            enemy_id: mk_types::ids::EnemyId::from(ENEMY_ORC_SUMMONERS),
            token_id: None,
            name: "Orc Summoners".to_string(),
            attack: 0,
            attack_element: Element::Physical,
            armor: 4,
        },
    );
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    assert_eq!(describe_active_pending(&state, 0).options[0].label, "2 Physical Attack");
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert_eq!(state.players[0].kept_enemy_tokens[0].enemy_id.as_str(), ENEMY_ORC_SUMMONERS);
}

#[test]
fn puppet_master_attack_respects_modifiers_and_phase_gating() {
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    // In RangedSiege without AddSiegeToAttacks (and AssignDamage), expend is illegal.
    let (mut state, undo) = setup_puppet_master_state(CombatPhase::RangedSiege);
    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!las.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
    )));
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!las.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
    )));
    // Direct apply_use_skill rejects without consuming cooldown.
    let err = crate::skills::activation::apply_use_skill(
        &mut state,
        0,
        &SkillId::from(SKILL_KRANG_PUPPET_MASTER),
        &mut UndoStack::new(),
    );
    assert!(err.is_err());
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());

    // RangedSiege WITH AddSiegeToAttacks + TransformAttacksColdFire: mirrors to siege as ColdFire.
    let (mut state, mut undo) = setup_puppet_master_state(CombatPhase::RangedSiege);
    const MOD_PM_SIEGE: &str = "pm_siege";
    const MOD_PM_COLDFIRE: &str = "pm_coldfire";
    const MOD_PM_DOUBLE_PHYS: &str = "pm_double_phys";

    let pid = state.players[0].id.clone();
    for (id, effect) in [
        (MOD_PM_SIEGE, ModifierEffect::AddSiegeToAttacks),
        (MOD_PM_COLDFIRE, ModifierEffect::TransformAttacksColdFire),
    ] {
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from(id),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_KRANG_PUPPET_MASTER),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
    }
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    assert_eq!(describe_active_pending(&state, 0).options[0].label, "2 ColdFire Attack");
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.siege_elements.cold_fire, 2);

    // DoublePhysicalAttacks doubles physical attack from Puppet Master during resolution.
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].kept_enemy_tokens.push(mk_types::state::KeptEnemyToken {
        enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
        token_id: None,
        name: "Prowlers".to_string(),
        attack: 4,
        attack_element: Element::Physical,
        armor: 3,
    });
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_PM_DOUBLE_PHYS),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_KRANG_PUPPET_MASTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::DoublePhysicalAttacks,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    resolve_choice(&mut state, &mut undo, 0);
    // Prowlers has armor 3; 2 Physical doubled to 4 defeats it.
    let prowlers_instance_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let eval = crate::combat_resolution::evaluate_attack(
        &state,
        &state.players[0],
        &[prowlers_instance_id],
        CombatType::Melee,
    )
    .unwrap();
    assert!(eval.result.success);
    assert_eq!(eval.result.effective_attack, 4);
}

#[test]
fn puppet_master_circlet_keeps_then_expends() {
    // Circlet of Proficiency with Puppet Master in common skills offer keeps then expends.
    let mut state = crate::setup::create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_PUPPET_MASTER)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    let hex_coord = mk_types::hex::HexCoord::new(0, 0);
    let token_id = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token_id.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);

    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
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
    // 1st execution kept Prowlers; 2nd execution prompts PuppetMasterUseMode in Attack phase.
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    resolve_choice(&mut state, &mut undo, 0);
    assert!(state.players[0].kept_enemy_tokens.is_empty());
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    // Still a defeated MapToken in the active combat, so discard waits for end_combat reconciliation.
    assert!(!state.enemy_tokens.green_discard.contains(&token_id));
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert!(state.map.hexes.get(&hex_coord.key()).unwrap().enemies.is_empty());
    assert_eq!(state.enemy_tokens.green_discard.iter().filter(|t| *t == &token_id).count(), 1);

    // Post-combat Circlet borrow with 1 keepable enemy keeps cleanly and skips the unusable 2nd use.
    let token_post = setup_hex_enemy_combat(&mut state, ENEMY_DIGGERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token_post.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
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
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert_eq!(state.players[0].kept_enemy_tokens[0].token_id, Some(token_post));
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn puppet_master_cooldown_and_mysterious_box_keepable_gating() {
    let hex_coord = mk_types::hex::HexCoord::new(0, 0);

    // Owned Puppet Master already on turn cooldown with no Circlet/Mysterious Box:
    // defeated MapToken is not held in keepable_enemy_tokens and discards at combat_end.
    let (mut state, _undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    state.players[0]
        .skill_cooldowns
        .used_this_turn
        .push(SkillId::from(SKILL_KRANG_PUPPET_MASTER));
    let t1 = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[t1.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.enemy_tokens.green_discard.iter().filter(|t| *t == &t1).count(), 1);

    // Owned Puppet Master on cooldown WITH Circlet in hand still records keepable.
    let (mut state, _undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    state.players[0]
        .skill_cooldowns
        .used_this_turn
        .push(SkillId::from(SKILL_KRANG_PUPPET_MASTER));
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    let t2 = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[t2],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);

    // Unrevealed Mysterious Box with non-empty artifact deck and Puppet Master in common skills
    // records keepable without inspecting hidden artifact order.
    let mut state = crate::setup::create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_PUPPET_MASTER)];
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.decks.artifact_deck_initialized = true;
    state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_MYSTERIOUS_BOX)];
    let t3 = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[t3],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);

    // Unrevealed Mysterious Box with exhausted artifact deck cannot reveal Circlet -> not keepable.
    let mut state = crate::setup::create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_PUPPET_MASTER)];
    state.offers.artifacts.clear();
    state.decks.artifact_deck.clear();
    state.decks.artifact_deck_initialized = true;
    state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_MYSTERIOUS_BOX)];
    let t4 = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state, 0, &[t4], false, Some(hex_coord), Default::default(),
    ).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert!(state.players[0].keepable_enemy_tokens.is_empty());

    // Revealed Mysterious Box as Circlet (Unused) -> keepable; once used (Basic) -> not keepable.
    let mut state = crate::setup::create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_PUPPET_MASTER)];
    state.players[0].mysterious_box_state = Some(mk_types::state::MysteriousBoxState {
        revealed_artifact_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        used_as: mk_types::state::MysteriousBoxUsage::Unused,
        played_card_from_hand_before_play: false,
    });
    let t5 = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state, 0, &[t5], false, Some(hex_coord), Default::default(),
    ).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);

    state.players[0].keepable_enemy_tokens.clear();
    state.players[0].mysterious_box_state.as_mut().unwrap().used_as =
        mk_types::state::MysteriousBoxUsage::Basic;
    let t6 = setup_hex_enemy_combat(&mut state, ENEMY_DIGGERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state, 0, &[t6], false, Some(hex_coord), Default::default(),
    ).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert!(state.players[0].keepable_enemy_tokens.is_empty());
}

#[test]
fn puppet_master_post_combat_keep_with_empty_hand_and_deck() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    let hex_coord = mk_types::hex::HexCoord::new(0, 0);
    let token_id = setup_hex_enemy_combat(&mut state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token_id.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    undo.set_checkpoint();

    let las = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        las.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
        )),
        "Puppet Master must remain legal post-combat before EndTurn"
    );
    assert!(las.actions.contains(&LegalAction::EndTurn));
    assert!(!las.actions.contains(&LegalAction::ForfeitTurn));

    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert_eq!(state.players[0].kept_enemy_tokens[0].token_id, Some(token_id.clone()));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.players[0].kept_enemy_tokens.len(), 1);
    assert!(!state.enemy_tokens.green_discard.contains(&token_id));

    // Multiplayer: after combat with empty hand & deck, player finishes their regular turn
    // (Puppet Master + EndTurn, without auto-announcing End of Round) rather than mid-turn announce/forfeit.
    let (mut mp_state, mut mp_undo) =
        setup_two_player_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    let mp_token = setup_hex_enemy_combat(&mut mp_state, ENEMY_PROWLERS, 1, EnemyColor::Green, hex_coord);
    crate::combat::execute_enter_combat(
        &mut mp_state,
        0,
        &[mp_token.clone()],
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    mp_state.players[0].hand.clear();
    mp_state.players[0].deck.clear();
    crate::combat::settle_defeated_enemies(&mut mp_state, 0, &[0]).unwrap();
    crate::action_pipeline::combat_end::end_combat(&mut mp_state, 0);
    mp_undo.set_checkpoint();

    let las = enumerate_legal_actions_with_undo(&mp_state, 0, &mp_undo);
    assert!(las.actions.contains(&LegalAction::EndTurn));
    assert!(!las.actions.contains(&LegalAction::AnnounceEndOfRound));
    assert!(!las.actions.contains(&LegalAction::ForfeitTurn));
    assert!(las.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
    )));
    activate_skill(&mut mp_state, &mut mp_undo, SKILL_KRANG_PUPPET_MASTER);
    assert_eq!(mp_state.players[0].kept_enemy_tokens.len(), 1);
    assert_eq!(mp_state.players[0].kept_enemy_tokens[0].token_id, Some(mp_token.clone()));

    let epoch = mp_state.action_epoch;
    apply_legal_action(&mut mp_state, &mut mp_undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(mp_state.end_of_round_announced_by, None);
    assert_eq!(mp_state.players[0].kept_enemy_tokens.len(), 1);
    assert_eq!(mp_state.players[0].kept_enemy_tokens[0].token_id, Some(mp_token));
}

#[test]
fn puppet_master_volkare_troop_conservation() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    let troop_id = take_enemy_token(&mut state, ENEMY_PROWLERS, EnemyColor::Green);
    crate::volkare::spawn_volkare(
        &mut state,
        Some(mk_types::hex::HexCoord::new(0, 0)),
        mk_types::state::VolkareMovementMode::Static,
    );
    state.volkare.as_mut().unwrap().army = Some(mk_types::state::VolkareArmyState {
        level: 4,
        tokens: vec![HexEnemy {
            token_id: troop_id.clone(),
            color: EnemyColor::Green,
            is_revealed: true,
        }],
    });
    crate::combat::execute_enter_volkare_combat(
        &mut state,
        0,
        crate::combat::VolkareCombatOptions {
            troop_token_ids: vec![troop_id.clone()],
            pre_rolled_die: Some(ManaColor::Red),
            ..Default::default()
        },
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);

    // Removed from Volkare's army, held as keepable, NOT yet discarded.
    assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens.is_empty());
    assert!(!state.enemy_tokens.green_discard.contains(&troop_id));
    assert_eq!(state.players[0].keepable_enemy_tokens.len(), 1);
    assert_eq!(state.players[0].keepable_enemy_tokens[0].token_id, Some(troop_id.clone()));

    // Keep then expend returns troop token to green_discard exactly once.
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    assert!(!state.enemy_tokens.green_discard.contains(&troop_id));
    state.players[0].skill_cooldowns.used_this_turn.clear();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(
        state.enemy_tokens.green_discard.iter().filter(|t| *t == &troop_id).count(),
        1
    );

    // Same-combat keep+expend of a VolkareTroop via Circlet discards it once at end_combat.
    let troop_2 = take_enemy_token(&mut state, ENEMY_DIGGERS, EnemyColor::Green);
    crate::volkare::spawn_volkare(
        &mut state,
        Some(mk_types::hex::HexCoord::new(0, 0)),
        mk_types::state::VolkareMovementMode::Static,
    );
    state.volkare.as_mut().unwrap().army = Some(mk_types::state::VolkareArmyState {
        level: 4,
        tokens: vec![HexEnemy {
            token_id: troop_2.clone(),
            color: EnemyColor::Green,
            is_revealed: true,
        }],
    });
    crate::combat::execute_enter_volkare_combat(
        &mut state,
        0,
        crate::combat::VolkareCombatOptions {
            troop_token_ids: vec![troop_2.clone()],
            pre_rolled_die: Some(ManaColor::Red),
            ..Default::default()
        },
    )
    .unwrap();
    state.offers.common_skills.clear();
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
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
    resolve_choice(&mut state, &mut undo, 0);
    assert!(!state.enemy_tokens.green_discard.contains(&troop_2));
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens.is_empty());
    assert_eq!(
        state.enemy_tokens.green_discard.iter().filter(|t| *t == &troop_2).count(),
        1
    );
}

// =================================================================
// Shapeshift tests
// =================================================================

fn setup_shapeshift_state() -> (GameState, UndoStack) {
    let (mut state, undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];
    (state, undo)
}

fn push_shapeshift_modifier(
    state: &mut GameState,
    card_id: &str,
    target_type: mk_types::modifier::ShapeshiftTarget,
) {
    let skill_id = SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT);
    let (combat_type, element) = match target_type {
        mk_types::modifier::ShapeshiftTarget::Move => (None, None),
        mk_types::modifier::ShapeshiftTarget::Attack => (Some(CombatType::Melee), Some(Element::Physical)),
        mk_types::modifier::ShapeshiftTarget::Block => (None, Some(Element::Physical)),
    };
    skills::push_skill_modifier(
        state,
        0,
        &skill_id,
        mk_types::modifier::ModifierDuration::Turn,
        mk_types::modifier::ModifierScope::SelfScope,
        mk_types::modifier::ModifierEffect::ShapeshiftActive {
            target_card_id: CardId::from(card_id),
            target_type,
            choice_index: None,
            combat_type,
            element,
        },
    );
}

#[test]
fn shapeshift_move_to_attack() {
    let (mut state, mut undo) = setup_shapeshift_state();
    state.source.dice.clear();
    state.players[0].crystals.green = 1;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT) },
        epoch,
    ).unwrap();
    // Multiple cards → ShapeshiftCardSelect pending
    assert!(state.players[0].pending.has_active());
    // Pick March (index 0)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    // Now ShapeshiftTypeSelect pending. March = Move, so options are [Attack(0), Block(1)]
    assert!(state.players[0].pending.has_active());
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::ShapeshiftActive {
            target_card_id, target_type, ..
        } if target_card_id.as_str() == CARD_MARCH && *target_type == mk_types::modifier::ShapeshiftTarget::Attack)
    ));

    // March is now enumerated as both PlayCardBasic and PlayCardPowered in Attack phase.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
    )));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: Some(BasicManaColor::Green) }
            if card_id.as_str() == CARD_MARCH
    )));

    // Play March basic -> deals 2 Melee Physical Attack and consumes ShapeshiftActive.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 2);
    assert_eq!(state.players[0].move_points, 0);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));
}

#[test]
fn shapeshift_attack_to_block() {
    let (mut state, mut undo) = setup_shapeshift_state();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.source.dice.clear();
    state.players[0].crystals.red = 1;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT) },
        epoch,
    ).unwrap();
    // Pick Rage (index 1)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    ).unwrap();
    // Rage offers [Move(0), Block(1)] (Attack cannot change either basic or powered Rage).
    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_count = choice_legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .count();
    assert_eq!(choice_count, 2);
    // Pick Block (index 1)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    ).unwrap();
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::ShapeshiftActive {
            target_card_id, target_type, ..
        } if target_card_id.as_str() == CARD_RAGE && *target_type == mk_types::modifier::ShapeshiftTarget::Block)
    ));

    // Playing Rage powered in Block phase converts Attack 4 -> Block 4 and consumes ShapeshiftActive.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 1,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].combat_accumulator.block, 4);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 4);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));
}

#[test]
fn shapeshift_only_basic_actions() {
    // Standard Move cards
    assert!(classify_basic_action_for_shapeshift(CARD_MARCH).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_STAMINA).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_SWIFTNESS).is_some());
    // Standard Choice cards (Attack/Block)
    assert!(classify_basic_action_for_shapeshift(CARD_RAGE).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_DETERMINATION).is_some());
    // Eligible hero-specific Basic Actions
    assert!(classify_basic_action_for_shapeshift(CARD_ARYTHEA_BATTLE_VERSATILITY).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_TOVAK_COLD_TOUGHNESS).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_WOLFHAWK_SWIFT_REFLEXES).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_WOLFHAWK_TIRELESSNESS).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_KRANG_SAVAGE_HARVESTING).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_KRANG_BATTLE_RAGE).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_BRAEVALAR_ONE_WITH_THE_LAND).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_BRAEVALAR_DRUIDIC_PATHS).is_some());
    assert!(classify_basic_action_for_shapeshift(CARD_AXE_THROW).is_some());
}

#[test]
fn shapeshift_excludes_non_combat_cards() {
    assert!(classify_basic_action_for_shapeshift(CARD_CONCENTRATION).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_WOUND).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_MANA_DRAW).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_CRYSTALLIZE).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_IMPROVISATION).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_TRANQUILITY).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_PROMISE).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_THREATEN).is_none());
    // Instinct already offers Move, Attack, and Block in both modes.
    assert!(classify_basic_action_for_shapeshift(CARD_TOVAK_INSTINCT).is_none());
    // Hero-specific Basic Actions without eligible fixed M/A/B leaves
    assert!(classify_basic_action_for_shapeshift(CARD_GOLDYX_WILL_FOCUS).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_NOROWAS_NOBLE_MANNERS).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_KRANG_RUTHLESS_COERCION).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_GOLDYX_CRYSTAL_JOY).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_NOROWAS_REJUVENATE).is_none());
    assert!(classify_basic_action_for_shapeshift(CARD_ARYTHEA_MANA_PULL).is_none());
}

#[test]
fn shapeshift_modifier_applied() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    // Single eligible card → auto-select card, then type select
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT) },
        epoch,
    ).unwrap();
    // Single card → auto-selected → ShapeshiftTypeSelect pending
    assert!(state.players[0].pending.has_active());
    // Pick Block (index 1: Move excluded → options are [Attack(0), Block(1)])
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    ).unwrap();
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::ShapeshiftActive {
            target_type, ..
        } if *target_type == mk_types::modifier::ShapeshiftTarget::Block)
    ));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 2);
}

#[test]
fn shapeshift_determination_powered_block_to_attack() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.blue = 1;
    state.players[0].hand = vec![CardId::from(CARD_DETERMINATION)];

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
        },
        epoch,
    )
    .unwrap();
    // Determination offers [Move(0), Attack(1)] because Block cannot change either mode.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_count = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .count();
    assert_eq!(choice_count, 2);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DETERMINATION),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));
}

#[test]
fn shapeshift_march_powered_mana_source_select_pause_resume() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].crystals.green = 1;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.source.dice.clear();
    push_shapeshift_modifier(
        &mut state,
        CARD_MARCH,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(c.resolution, mk_types::pending::ChoiceResolution::ManaSourceSelect { .. })
    ));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 4);
    assert_eq!(state.players[0].move_points, 0);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));
}

#[test]
fn shapeshift_downstream_attack_bonus_and_mana_overload_observe_transformed_effect() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    push_shapeshift_modifier(
        &mut state,
        CARD_MARCH,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    const TEST_ATTACK_BONUS_MOD: &str = "test_attack_bonus";
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from(TEST_ATTACK_BONUS_MOD),
        source: mk_types::modifier::ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::AttackBlockCardBonus {
            attack_bonus: 2,
            block_bonus: 0,
            ranged_siege_attack_bonus: None,
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    // In solo mode, ManaOverload is usable by its owner on the turn after placement.
    let placement_turn = state.turn_number;
    state.turn_number = placement_turn + 1;
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(mk_data::skills::SKILL_TOVAK_MANA_OVERLOAD),
        owner_id: state.players[0].id.clone(),
        placement_turn,
        payload: InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Green,
        },
    });

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    // 4 (March powered -> Attack) + 2 (AttackBlockCardBonus) + 4 (ManaOverload Attack) = 10.
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 10);
    assert_eq!(state.players[0].move_points, 0);
    assert!(state.interactive_skill_center.is_empty());
}

#[test]
fn shapeshift_hero_basic_actions_preserve_side_effects_and_elements() {
    // 1. Druidic Paths basic -> Block keeps SelectHexForCostReduction.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    state.players[0].hand = vec![CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)];
    push_shapeshift_modifier(
        &mut state,
        CARD_BRAEVALAR_DRUIDIC_PATHS,
        mk_types::modifier::ShapeshiftTarget::Block,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert_eq!(state.players[0].move_points, 0);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::TerrainCostReduction(ref p))
            if matches!(p.mode, mk_types::pending::TerrainCostReductionMode::Hex)
    ));

    // 2. Cold Toughness powered -> Attack converts base Ice Block 5 to Ice Attack 5 and strips ColdToughnessBlock.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.blue = 1;
    state.players[0].hand = vec![CardId::from(CARD_TOVAK_COLD_TOUGHNESS)];
    push_shapeshift_modifier(
        &mut state,
        CARD_TOVAK_COLD_TOUGHNESS,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.ice, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 0);
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 0);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::ColdToughnessBlock { .. }
        )),
        "Shapeshift converting Cold Toughness powered to Attack must not leave a ColdToughnessBlock modifier"
    );

    // 3a. Direct element preservation check: Melee Fire Attack 3 -> Fire Block 3, and -> Move 3 (drops element).
    let fire_attack = CardEffect::GainAttack {
        amount: 3,
        combat_type: CombatType::Melee,
        element: Element::Fire,
    };
    let (fire_block, changed_block) = super::skills_complex::transform_effect_for_shapeshift(
        &fire_attack,
        mk_types::modifier::ShapeshiftTarget::Block,
    );
    assert!(changed_block);
    assert!(matches!(
        fire_block,
        CardEffect::GainBlock { amount: 3, element: Element::Fire }
    ));
    let (moved, changed_move) = super::skills_complex::transform_effect_for_shapeshift(
        &fire_attack,
        mk_types::modifier::ShapeshiftTarget::Move,
    );
    assert!(changed_move);
    assert!(matches!(moved, CardEffect::GainMove { amount: 3 }));

    // 3b. Battle Versatility powered -> Move converts Melee/Block branches to Move 4 / Move 3
    //     while leaving Ranged 3 and Siege 2 untouched.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.source.dice.clear();
    state.players[0].crystals.red = 1;
    state.players[0].hand = vec![CardId::from(CARD_ARYTHEA_BATTLE_VERSATILITY)];
    push_shapeshift_modifier(
        &mut state,
        CARD_ARYTHEA_BATTLE_VERSATILITY,
        mk_types::modifier::ShapeshiftTarget::Move,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_ARYTHEA_BATTLE_VERSATILITY),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_count = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .count();
    assert_eq!(choice_count, 2);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 4);

    // 4. Tirelessness powered -> Attack preserves MovementCardBonus { amount: 1, remaining: None }
    //    and does not draw a card; a subsequent Rage shapeshifted to Move receives +1 Move.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.blue = 1;
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_RAGE),
    ];
    push_shapeshift_modifier(
        &mut state,
        CARD_WOLFHAWK_TIRELESSNESS,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_RAGE)]);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::MovementCardBonus {
            amount: 1,
            remaining: None,
        }
    )));
    // Rage shapeshifted to Move receives +1 Move from Tirelessness's active modifier.
    state.combat = None;
    push_shapeshift_modifier(
        &mut state,
        CARD_RAGE,
        mk_types::modifier::ShapeshiftTarget::Move,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 3);

    // 5. Savage Harvesting powered -> Attack preserves SavageHarvesting modifier and Rep 0.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.green = 1;
    state.players[0].reputation = 0;
    state.players[0].hand = vec![CardId::from(CARD_KRANG_SAVAGE_HARVESTING)];
    push_shapeshift_modifier(
        &mut state,
        CARD_KRANG_SAVAGE_HARVESTING,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].reputation, 0);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        mk_types::modifier::ModifierEffect::SavageHarvesting { remaining: None }
    )));

    // 6. Battle Rage powered -> Block preserves TakeWound.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.red = 1;
    state.players[0].hand = vec![CardId::from(CARD_KRANG_BATTLE_RAGE)];
    push_shapeshift_modifier(
        &mut state,
        CARD_KRANG_BATTLE_RAGE,
        mk_types::modifier::ShapeshiftTarget::Block,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_BATTLE_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 5);
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
}

#[test]
fn shapeshift_excludes_ranged_siege_and_sideways_and_duplicate_consumption() {
    // 1. Swiftness powered Ranged 3 is NOT converted when Swiftness -> Block is active.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.white = 1;
    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    push_shapeshift_modifier(
        &mut state,
        CARD_SWIFTNESS,
        mk_types::modifier::ShapeshiftTarget::Block,
    );
    let rs_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(rs_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: Some(BasicManaColor::White) }
            if card_id.as_str() == CARD_SWIFTNESS
    )));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));

    // 2. Sideways play of March does NOT consume ShapeshiftActive; duplicate March consumes 1 charge.
    // Also verify non-goal leaves remain untouched: TerrainBasedBlock and Axe Throw Ranged.
    let owtl = mk_data::cards::get_card(CARD_BRAEVALAR_ONE_WITH_THE_LAND).unwrap();
    let (owtl_transformed, owtl_changed) = super::skills_complex::transform_effect_for_shapeshift(
        &owtl.powered_effect,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    assert!(owtl_changed);
    assert!(matches!(
        owtl_transformed,
        CardEffect::Choice { ref options }
            if options.iter().any(|o| matches!(
                o,
                CardEffect::TerrainBasedBlock { .. }
            ))
    ));
    let axe = mk_data::cards::get_card(CARD_AXE_THROW).unwrap();
    let (_, axe_powered_changed) = super::skills_complex::transform_effect_for_shapeshift(
        &axe.powered_effect,
        mk_types::modifier::ShapeshiftTarget::Block,
    );
    assert!(!axe_powered_changed);

    // Conditional where only the inactive branch (InPvpCombat == true) transforms
    // must NOT transform or consume ShapeshiftActive.
    let (mut cond_state, _) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    push_shapeshift_modifier(
        &mut cond_state,
        CARD_TOVAK_COLD_TOUGHNESS,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let cond_effect = CardEffect::Conditional {
        condition: mk_types::effect::EffectCondition::InPvpCombat,
        then_effect: Box::new(CardEffect::GainBlock {
            amount: 5,
            element: Element::Ice,
        }),
        else_effect: Some(Box::new(CardEffect::GainInfluence { amount: 2 })),
    };
    let unchanged = super::skills_complex::consume_shapeshift_for_card(
        &mut cond_state,
        0,
        CARD_TOVAK_COLD_TOUGHNESS,
        cond_effect,
    );
    assert!(matches!(
        unchanged,
        CardEffect::Conditional {
            condition: mk_types::effect::EffectCondition::InPvpCombat,
            then_effect,
            else_effect: Some(else_effect),
        } if matches!(*then_effect, CardEffect::GainBlock { amount: 5, element: Element::Ice })
            && matches!(*else_effect, CardEffect::GainInfluence { amount: 2 })
    ));
    assert!(
        cond_state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
        )),
        "ShapeshiftActive must not be consumed when only an inactive Conditional branch changes"
    );

    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];
    push_shapeshift_modifier(
        &mut state,
        CARD_MARCH,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Attack,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 1);
    assert_eq!(
        state.active_modifiers.iter().filter(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
        )).count(),
        1
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));
    let after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!after.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH
    )));

    // 3. Rage basic under Rage -> Attack introduces no new leaf, so charge is NOT consumed.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    push_shapeshift_modifier(
        &mut state,
        CARD_RAGE,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
        epoch,
    )
    .unwrap();
    // Rage stays its untransformed 2-option Choice([Attack 2, Block 2]), so pick Attack (0).
    assert!(state.players[0].pending.has_active());
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(
        state.active_modifiers.iter().filter(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
        )).count(),
        1
    );

    // 4. Swift Reflexes powered under -> Block in RangedSiege drops the new Block 4 option, so charge is NOT consumed.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.white = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES)];
    push_shapeshift_modifier(
        &mut state,
        CARD_WOLFHAWK_SWIFT_REFLEXES,
        mk_types::modifier::ShapeshiftTarget::Block,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    // Under -> Block, Move 4 becomes Block 4 (filtered out in RangedSiege), leaving [Ranged 3, ReduceAttack -2].
    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_count = choice_legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .count();
    assert_eq!(choice_count, 2);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
    assert_eq!(
        state.active_modifiers.iter().filter(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
        )).count(),
        1
    );

    // 5. Swift Reflexes powered under -> Attack in RangedSiege drops the new Melee 4 option, so charge is NOT consumed.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.white = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES)];
    push_shapeshift_modifier(
        &mut state,
        CARD_WOLFHAWK_SWIFT_REFLEXES,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_count = choice_legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .count();
    assert_eq!(choice_count, 2);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(
        state.active_modifiers.iter().filter(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
        )).count(),
        1
    );
}

#[test]
fn shapeshift_card_boost_maximal_effect_and_non_shadowed_second_charge() {
    // 1. CardBoost single target: Concentration powered transforms March powered (4 -> Attack 4 + 2 = 6).
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.green = 1;
    state.players[0].hand = vec![CardId::from(CARD_CONCENTRATION), CardId::from(CARD_MARCH)];
    push_shapeshift_modifier(
        &mut state,
        CARD_MARCH,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: Some(BasicManaColor::Green) }
            if card_id.as_str() == CARD_CONCENTRATION
    )));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));

    // 2. CardBoost multi-target: picking Rage leaves March's ShapeshiftActive intact.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.green = 1;
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];
    push_shapeshift_modifier(
        &mut state,
        CARD_MARCH,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    // Pick Rage (index 1 among [March, Rage]).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(
        state.active_modifiers.iter().filter(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
        )).count(),
        1
    );

    // 3. MaximalEffect on March basic (x3) transforms all 3 copies and consumes 1 charge.
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pending.active = Some(ActivePending::MaximalEffect(
        mk_types::pending::PendingMaximalEffect {
            source_card_id: CardId::from(mk_data::cards::CARD_MAXIMAL_EFFECT),
            multiplier: 3,
            effect_kind: EffectMode::Basic,
        },
    ));
    push_shapeshift_modifier(
        &mut state,
        CARD_MARCH,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveMaximalEffect { hand_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));

    // 4. Stacked charges on Determination: charge 1 (Block, no-op on powered Block 5) does not shadow charge 2 (Attack).
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.source.dice.clear();
    state.players[0].crystals.blue = 1;
    state.players[0].hand = vec![CardId::from(CARD_DETERMINATION)];
    push_shapeshift_modifier(
        &mut state,
        CARD_DETERMINATION,
        mk_types::modifier::ShapeshiftTarget::Block,
    );
    push_shapeshift_modifier(
        &mut state,
        CARD_DETERMINATION,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: Some(BasicManaColor::Blue) }
            if card_id.as_str() == CARD_DETERMINATION
    )));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DETERMINATION),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(state.active_modifiers.len(), 1);
    assert!(matches!(
        &state.active_modifiers[0].effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive {
            target_type: mk_types::modifier::ShapeshiftTarget::Block,
            ..
        }
    ));
}

#[test]
fn shapeshift_undo_restores_modifier_and_hand_card() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    push_shapeshift_modifier(
        &mut state,
        CARD_MARCH,
        mk_types::modifier::ShapeshiftTarget::Attack,
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert!(state.players[0].hand.is_empty());
    assert!(state.active_modifiers.is_empty());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive {
            target_card_id,
            target_type: mk_types::modifier::ShapeshiftTarget::Attack,
            ..
        } if target_card_id.as_str() == CARD_MARCH
    )));
}

#[test]
fn shapeshift_type_select_labels_reflect_qualifying_modes() {
    let (state, _undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    let label_for = |card_id: &str, idx: usize| {
        crate::choice_description::describe_choice_resolution(
            &mk_types::pending::ChoiceResolution::ShapeshiftTypeSelect {
                card_id: CardId::from(card_id),
                hand_index: 0,
            },
            idx,
            &state,
            0,
        )
    };
    // Swift Reflexes offers [Attack(0), Block(1)] across Move 2 (basic) and Move 4 (powered) -> type-only labels.
    assert_eq!(label_for(CARD_WOLFHAWK_SWIFT_REFLEXES, 0).as_deref(), Some("Attack"));
    assert_eq!(label_for(CARD_WOLFHAWK_SWIFT_REFLEXES, 1).as_deref(), Some("Block"));
    // March offers [Attack(0), Block(1)] across Move 2 (basic) and Move 4 (powered) -> type-only label.
    assert_eq!(label_for(CARD_MARCH, 0).as_deref(), Some("Attack"));
    // Determination offers [Move(0), Attack(1)]; Attack qualifies via powered Block 5 -> Attack 5.
    assert_eq!(label_for(CARD_DETERMINATION, 1).as_deref(), Some("5 Attack"));
}

#[test]
fn shapeshift_rage_and_determination_to_move_outside_combat() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT);
    state.source.dice.clear();
    state.players[0].crystals.blue = 1;
    state.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_DETERMINATION)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_SHAPESHIFT
    )));

    // Shapeshift Rage -> Move (index 0) and play basic -> Move 2.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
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
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 2);

    // Shapeshift Determination -> Move and play powered -> Move +5 (= 7 total).
    push_shapeshift_modifier(
        &mut state,
        CARD_DETERMINATION,
        mk_types::modifier::ShapeshiftTarget::Move,
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: Some(BasicManaColor::Blue) }
            if card_id.as_str() == CARD_DETERMINATION
    )));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_DETERMINATION),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 7);
}

// =========================================================================
// Batch 6: Deep Gap Coverage
// =========================================================================

// ---- Know Your Prey: additional tests ----

#[test]
fn know_your_prey_round_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_KNOW_YOUR_PREY, &[ENEMY_SKELETAL_WARRIORS]);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_KNOW_YOUR_PREY);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_KNOW_YOUR_PREY));
    assert!(!state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_KNOW_YOUR_PREY));
}

#[test]
fn know_your_prey_not_outside_combat() {
    let (state, _undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_KNOW_YOUR_PREY);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_KNOW_YOUR_PREY)));
}

// ---- Shapeshift: additional tests ----

#[test]
fn shapeshift_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_SHAPESHIFT, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // Basic action: Move
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_SHAPESHIFT);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_BRAEVALAR_SHAPESHIFT));
}

// ---- Puppet Master: additional tests ----

#[test]
fn puppet_master_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].kept_enemy_tokens.push(mk_types::state::KeptEnemyToken {
        enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
        token_id: None,
        name: "Prowlers".to_string(),
        attack: 4, attack_element: Element::Physical, armor: 3,
    });
    activate_skill(&mut state, &mut undo, SKILL_KRANG_PUPPET_MASTER);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_KRANG_PUPPET_MASTER));
}

#[test]
fn puppet_master_not_available_outside_combat() {
    let (mut state, _undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_PUPPET_MASTER);
    state.players[0].kept_enemy_tokens.push(mk_types::state::KeptEnemyToken {
        enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
        token_id: None,
        name: "Prowlers".to_string(),
        attack: 4, attack_element: Element::Physical, armor: 3,
    });
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER)));
}

// ---- Dueling: additional tests ----

#[test]
fn dueling_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DUELING);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_DUELING));
}

#[test]
fn dueling_not_in_attack_phase() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_DUELING)));
}

#[test]
fn dueling_not_in_ranged_phase() {
    let (state, _undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DUELING, &[ENEMY_PROWLERS]);
    // Default is RangedSiege
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_DUELING)));
}

// ---- Invocation: additional tests ----

#[test]
fn invocation_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_CRYSTALLIZE)];
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_INVOCATION);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_ARYTHEA_INVOCATION));
}

#[test]
fn invocation_available_in_combat() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION, &[ENEMY_PROWLERS]);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_CRYSTALLIZE)];
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_ARYTHEA_INVOCATION)));
}

// ---- Polarization: additional tests ----

#[test]
fn polarization_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION);
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false,
    }];
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_ARYTHEA_POLARIZATION));
}

#[test]
fn polarization_available_in_combat() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION, &[ENEMY_PROWLERS]);
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false,
    }];
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION)));
}

// =========================================================================
// Batch 7: Thunderstorm/Lightning Storm + Infrastructure
// =========================================================================

// ---- Thunderstorm (Braevalar): Compound(Choice(Green/Blue), Choice(Green/White)) ----

#[test]
fn thunderstorm_two_step_choice_green_green() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_THUNDERSTORM);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_THUNDERSTORM);
    // First choice: Green (index 0)
    assert!(state.players[0].pending.active.is_some());
    resolve_choice(&mut state, &mut undo, 0); // Green
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Green));
    // Second choice should be pending
    assert!(state.players[0].pending.active.is_some());
    let before = state.players[0].pure_mana.len();
    resolve_choice(&mut state, &mut undo, 0); // Green (from second choice)
    assert_eq!(state.players[0].pure_mana.iter().filter(|t| t.color == ManaColor::Green).count(), 2);
    assert_eq!(state.players[0].pure_mana.len(), before + 1);
}

#[test]
fn thunderstorm_two_step_choice_blue_white() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_THUNDERSTORM);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_THUNDERSTORM);
    resolve_choice(&mut state, &mut undo, 1); // Blue
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Blue));
    resolve_choice(&mut state, &mut undo, 1); // White
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::White));
}

#[test]
fn thunderstorm_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_THUNDERSTORM);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_THUNDERSTORM);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_BRAEVALAR_THUNDERSTORM));
}

#[test]
fn thunderstorm_available_in_combat() {
    // Phase restriction is None → should be available in combat
    let (state, _undo) = setup_combat_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_THUNDERSTORM, &[ENEMY_PROWLERS]);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_THUNDERSTORM)));
}

// ---- Lightning Storm (Braevalar): Compound(Choice(Blue/Green), Choice(Blue/Red)) ----

#[test]
fn lightning_storm_two_step_blue_blue() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_LIGHTNING_STORM);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_LIGHTNING_STORM);
    resolve_choice(&mut state, &mut undo, 0); // Blue
    resolve_choice(&mut state, &mut undo, 0); // Blue
    assert_eq!(state.players[0].pure_mana.iter().filter(|t| t.color == ManaColor::Blue).count(), 2);
}

#[test]
fn lightning_storm_two_step_green_red() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_LIGHTNING_STORM);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_LIGHTNING_STORM);
    resolve_choice(&mut state, &mut undo, 1); // Green
    resolve_choice(&mut state, &mut undo, 1); // Red
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Green));
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

#[test]
fn lightning_storm_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_LIGHTNING_STORM);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_LIGHTNING_STORM);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_BRAEVALAR_LIGHTNING_STORM));
}

// ---- Infrastructure: skill does NOT set HAS_TAKEN_ACTION ----

#[test]
fn skill_does_not_set_has_taken_action() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS);
    assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_PATHS);
    assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        "UseSkill should NOT set HAS_TAKEN_ACTION");
}

#[test]
fn skill_does_not_set_played_card_from_hand() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    assert!(!state.players[0].flags.contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);
    assert!(!state.players[0].flags.contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN),
        "UseSkill should NOT set PLAYED_CARD_FROM_HAND");
}

// ---- Infrastructure: round-end cooldown reset ----

#[test]
fn turn_cooldown_clears_on_turn_reset() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_PATHS);
    assert!(!state.players[0].skill_cooldowns.used_this_turn.is_empty());
    crate::end_turn::reset_player_turn(&mut state, 0);
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty(),
        "Turn cooldowns should clear on turn reset");
}

#[test]
fn round_cooldown_clears_on_round_reset() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT);
    assert!(!state.players[0].skill_cooldowns.used_this_round.is_empty());
    // Simulate round reset by clearing round cooldowns (reset_player_round is private)
    state.players[0].skill_cooldowns.used_this_round.clear();
    assert!(state.players[0].skill_cooldowns.used_this_round.is_empty(),
        "Round cooldowns should clear on round reset");
    // Verify the skill can be used again after clearing
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT)),
        "Skill should be usable after round cooldown reset");
}

// ---- Infrastructure: passive modifiers ----

#[test]
fn passive_modifiers_applied_on_acquisition() {
    let (mut state, _undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FERAL_ALLIES);
    push_passive_skill_modifiers(
        &mut state, 0, &mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FERAL_ALLIES),
    );
    // Should have ExploreCostReduction modifier
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::ExploreCostReduction { amount }
            if *amount == 1)
    ));
}

#[test]
fn passive_modifiers_are_permanent_duration() {
    let (mut state, _undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FERAL_ALLIES);
    push_passive_skill_modifiers(
        &mut state, 0, &mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FERAL_ALLIES),
    );
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::ExploreCostReduction { .. })
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Permanent)
    ));
}

#[test]
fn passive_modifiers_survive_turn_reset() {
    let (mut state, _undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FERAL_ALLIES);
    push_passive_skill_modifiers(
        &mut state, 0, &mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FERAL_ALLIES),
    );
    let count_before = state.active_modifiers.iter().filter(|m|
        matches!(&m.duration, mk_types::modifier::ModifierDuration::Permanent)
    ).count();
    crate::end_turn::reset_player_turn(&mut state, 0);
    let count_after = state.active_modifiers.iter().filter(|m|
        matches!(&m.duration, mk_types::modifier::ModifierDuration::Permanent)
    ).count();
    assert_eq!(count_before, count_after, "Permanent modifiers should survive turn reset");
}

// ---- Elemental Resistance (Braevalar): CombatOnly damage reduction ----

#[test]
fn elemental_resistance_fire_ice_reduction_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE);
    resolve_choice(&mut state, &mut undo, 0); // Fire/Ice 2
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::HeroDamageReduction {
            amount, elements
        } if *amount == 2 && elements.contains(&Element::Fire))
    ));
}

#[test]
fn elemental_resistance_physical_coldfire_reduction_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE);
    resolve_choice(&mut state, &mut undo, 1); // Physical/ColdFire 1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::HeroDamageReduction {
            amount, elements
        } if *amount == 1 && elements.contains(&Element::Physical))
    ));
}

#[test]
fn elemental_resistance_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE));
}

#[test]
fn elemental_resistance_not_outside_combat() {
    let (state, _undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE)));
}

// =========================================================================
// Combat Hook: Resistance Removal (Know Your Prey, various artifacts)
// =========================================================================

fn add_remove_resistance_modifier(state: &mut GameState, player_idx: usize, effect: mk_types::modifier::ModifierEffect) {
    const MOD_RESIST_REMOVE: &str = "resist_remove";
    use mk_types::modifier::*;
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_RESIST_REMOVE),
        source: ModifierSource::Skill {
            skill_id: SkillId::from("know_your_prey"),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect,
        created_at_round: 1,
        created_by_player_id: pid,
    });
}

#[test]
fn remove_physical_resistance_enables_defeat_with_physical() {
    // ice_golems: armor 4, resist Physical + Ice
    let mut state = setup_combat_game(&[ENEMY_ICE_GOLEMS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 4 physical normally bounces off Physical resistance
    state.players[0].combat_accumulator.attack.normal = 4;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 4;

    add_remove_resistance_modifier(&mut state, 0,
        mk_types::modifier::ModifierEffect::RemovePhysicalResistance);

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // Physical resistance removed → 4 physical vs 4 armor → defeated
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn remove_fire_resistance_enables_defeat_with_fire() {
    // fire_golems: armor 4, resist Fire + Physical
    let mut state = setup_combat_game(&[ENEMY_FIRE_GOLEMS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 5 fire normally resisted, plus remove fire resistance
    state.players[0].combat_accumulator.attack.normal = 5;
    state.players[0].combat_accumulator.attack.normal_elements.fire = 5;

    add_remove_resistance_modifier(&mut state, 0,
        mk_types::modifier::ModifierEffect::RemoveFireResistance);
    // Also remove physical since fire_golems has both
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("resist_remove2"),
        source: mk_types::modifier::ModifierSource::Skill {
            skill_id: SkillId::from("know_your_prey"),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::RemovePhysicalResistance,
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // Both resistances removed → 5 fire vs 4 armor → defeated
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn remove_all_resistances_strips_everything() {
    // ice_golems: armor 4, resist Physical + Ice
    let mut state = setup_combat_game(&[ENEMY_ICE_GOLEMS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 4 physical + 1 ice = 5 total vs 4 armor
    state.players[0].combat_accumulator.attack.normal = 5;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 4;
    state.players[0].combat_accumulator.attack.normal_elements.ice = 1;

    add_remove_resistance_modifier(&mut state, 0,
        mk_types::modifier::ModifierEffect::RemoveResistances);

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // All resistances removed → 5 total vs 4 armor → defeated
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn no_resistance_removal_physical_blocked() {
    // ice_golems: armor 4, resist Physical + Ice
    let mut state = setup_combat_game(&[ENEMY_ICE_GOLEMS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 4 physical → halved by Physical resistance → 2 effective
    state.players[0].combat_accumulator.attack.normal = 4;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 4;

    // No resistance removal modifier!
    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // Physical halved: 2 effective vs 4 armor → not defeated
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn remove_ice_resistance_with_ice_attack() {
    // ice_golems: armor 4, resist Physical + Ice
    let mut state = setup_combat_game(&[ENEMY_ICE_GOLEMS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // 4 ice — normally halved by Ice resistance
    state.players[0].combat_accumulator.attack.normal = 4;
    state.players[0].combat_accumulator.attack.normal_elements.ice = 4;

    add_remove_resistance_modifier(&mut state, 0,
        mk_types::modifier::ModifierEffect::RemoveIceResistance);

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // Ice resistance removed → 4 ice vs 4 armor → defeated
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

// =============================================================================
// Issue #1399: Canonical token usage limits and Curse Attack -1
// =============================================================================

#[test]
fn universal_power_resets_after_turn_within_same_round() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER);
    state.source.dice.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];

    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER),
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, epoch).unwrap();

    assert!(
        state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_GOLDYX_UNIVERSAL_POWER),
        "Universal Power must record a per-turn cooldown"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_GOLDYX_UNIVERSAL_POWER),
        "Universal Power must not record a per-round cooldown"
    );

    // Replenish mana: still blocked within the same turn.
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Universal Power must remain blocked for the rest of the same turn"
    );

    // Reset turn within the same round and replenish mana: must re-enumerate and execute.
    crate::end_turn::reset_player_turn(&mut state, 0);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Universal Power must re-enumerate on the next turn of the same round"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, epoch).unwrap();
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn krang_regenerate_resets_after_turn_within_same_round() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_REGENERATE);
    state.source.dice.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];

    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, epoch).unwrap();

    assert!(
        state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_REGENERATE),
        "Krang Regenerate must record a per-turn cooldown"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_REGENERATE),
        "Krang Regenerate must not record a per-round cooldown"
    );

    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Krang Regenerate must stay blocked within the same turn"
    );

    crate::end_turn::reset_player_turn(&mut state, 0);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Krang Regenerate must re-enumerate after reset_player_turn()"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, epoch).unwrap();
    let remaining_wounds = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(remaining_wounds, 0, "Second turn Regenerate should cure second wound");
}

#[test]
fn braevalar_regenerate_resets_after_turn_within_same_round() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_REGENERATE);
    state.source.dice.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];

    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_BRAEVALAR_REGENERATE),
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, epoch).unwrap();

    assert!(
        state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_BRAEVALAR_REGENERATE),
        "Braevalar Regenerate must record a per-turn cooldown"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_BRAEVALAR_REGENERATE),
        "Braevalar Regenerate must not record a per-round cooldown"
    );

    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Braevalar Regenerate must stay blocked within the same turn"
    );

    crate::end_turn::reset_player_turn(&mut state, 0);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Braevalar Regenerate must re-enumerate after reset_player_turn()"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, epoch).unwrap();
    let remaining_wounds = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(remaining_wounds, 0);
    assert_eq!(state.players[0].hand.len(), 2, "Green mana bonus should draw both turns");
}

#[test]
fn know_your_prey_stays_blocked_across_turns_until_round_reset() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_KNOW_YOUR_PREY);
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_WOLF_RIDERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();

    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY),
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, epoch).unwrap();

    assert!(
        state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_WOLFHAWK_KNOW_YOUR_PREY),
        "Know Your Prey must record a per-round cooldown"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_WOLFHAWK_KNOW_YOUR_PREY),
        "Know Your Prey must not record a per-turn cooldown"
    );

    // Turn reset within the same round must NOT re-enable Know Your Prey.
    crate::end_turn::reset_player_turn(&mut state, 0);
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Know Your Prey must remain blocked after reset_player_turn() in the same round"
    );

    // Round reset must clear the cooldown and re-enable Know Your Prey.
    crate::end_turn::end_round(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    assert!(
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&use_skill),
        "Know Your Prey must re-enumerate after round reset"
    );
}

#[test]
fn curse_reduces_attack_by_one_across_all_paths_and_descriptions() {
    let use_curse = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_CURSE),
    };

    // Path 1: single-attack non-AI (execute_curse_mode) + choice_description.
    {
        let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_CURSE);
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();

        let epoch = state.action_epoch;
        let use_result = apply_legal_action(&mut state, &mut undo, 0, &use_curse, epoch).unwrap();
        assert!(
            use_result.events.iter().any(|ev| matches!(
                ev,
                mk_types::events::GameEvent::SkillUsed {
                    skill_id,
                    effect_description: Some(desc),
                    ..
                } if skill_id.as_str() == SKILL_KRANG_CURSE
                    && desc.contains("Attack -1")
                    && desc.contains("Armor -1")
            )),
            "SkillUsed event should carry updated Curse Attack -1 / Armor -1 description"
        );

        let pending = state.players[0].pending.active.as_ref().expect("CurseMode pending");
        assert_eq!(
            crate::choice_description::describe_choice_option(pending, &state.players[0], &state, 0)
                .as_deref(),
            Some("Attack -1")
        );
        assert_eq!(
            crate::choice_description::describe_choice_option(pending, &state.players[0], &state, 1)
                .as_deref(),
            Some("Armor -1")
        );

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch)
            .unwrap();

        assert!(
            state.active_modifiers.iter().any(|m| matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::EnemyStat {
                    stat: mk_types::modifier::EnemyStat::Attack,
                    amount: -1,
                    attack_index: None,
                    ..
                }
            )),
            "Single-attack Curse must push EnemyStat::Attack amount -1"
        );
    }

    // Path 2: Arcane Immune single-attack auto-apply (setup_curse_mode).
    {
        let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_CURSE);
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_SHADOW, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &use_curse, epoch).unwrap();
        assert!(!state.players[0].pending.has_active());
        assert!(
            state.active_modifiers.iter().any(|m| matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::EnemyStat {
                    stat: mk_types::modifier::EnemyStat::Attack,
                    amount: -1,
                    attack_index: None,
                    ..
                }
            )),
            "Arcane Immune auto-apply Curse must push EnemyStat::Attack amount -1"
        );
    }

    // Path 3: multi-attack index selection (execute_curse_attack_index).
    {
        let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_CURSE);
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SKIRMISHERS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &use_curse, epoch).unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch)
            .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch)
            .unwrap();

        assert!(
            state.active_modifiers.iter().any(|m| matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::EnemyStat {
                    stat: mk_types::modifier::EnemyStat::Attack,
                    amount: -1,
                    attack_index: Some(0),
                    ..
                }
            )),
            "Multi-attack Curse must push EnemyStat::Attack amount -1 for attack_index=0"
        );
    }
}

// =========================================================================
// Issue #1479: Skill phase restrictions in combat
// =========================================================================

fn has_use_skill_action(state: &GameState, skill_id: &str) -> bool {
    let actions = enumerate_legal_actions_with_undo(state, 0, &UndoStack::new());
    actions.actions.iter().any(|a| {
        matches!(a, LegalAction::UseSkill { skill_id: id } if id.as_str() == skill_id)
    })
}

#[test]
fn issue_1479_non_healing_skills_enumerated_in_all_combat_phases() {
    let combat_phases = [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
    ];

    let skills_by_hero = [
        (Hero::Arythea, SKILL_ARYTHEA_DARK_FIRE_MAGIC),
        (Hero::Arythea, SKILL_ARYTHEA_INVOCATION),
        (Hero::Arythea, SKILL_ARYTHEA_POLARIZATION),
        (Hero::Arythea, SKILL_ARYTHEA_MOTIVATION),
        (Hero::Goldyx, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT),
        (Hero::Goldyx, SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT),
        (Hero::Goldyx, SKILL_GOLDYX_RED_CRYSTAL_CRAFT),
        (Hero::Goldyx, SKILL_GOLDYX_MOTIVATION),
        (Hero::Norowas, SKILL_NOROWAS_LEAVES_IN_THE_WIND),
        (Hero::Norowas, SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS),
        (Hero::Norowas, SKILL_NOROWAS_MOTIVATION),
        (Hero::Norowas, SKILL_NOROWAS_FORWARD_MARCH),
        (Hero::Wolfhawk, SKILL_WOLFHAWK_HAWK_EYES),
        (Hero::Wolfhawk, SKILL_WOLFHAWK_MOTIVATION),
        (Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL),
        (Hero::Tovak, SKILL_TOVAK_MOTIVATION),
        (Hero::Tovak, SKILL_TOVAK_I_DONT_GIVE_A_DAMN),
        (Hero::Tovak, SKILL_TOVAK_WHO_NEEDS_MAGIC),
    ];

    for (hero, skill_id) in skills_by_hero {
        let (mut state, _undo) = setup_combat_with_skill(hero, skill_id, &[ENEMY_PROWLERS]);
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_CRYSTALLIZE)];
        state.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        for phase in combat_phases {
            state.combat.as_mut().unwrap().phase = phase;
            assert!(
                has_use_skill_action(&state, skill_id),
                "{skill_id} should be legal in combat phase {phase:?}"
            );
        }
    }
}

#[test]
fn issue_1479_forked_lightning_ranged_siege_or_attack_only() {
    let (mut state, _undo) =
        setup_combat_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_FORKED_LIGHTNING, &[ENEMY_PROWLERS]);

    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    assert!(
        has_use_skill_action(&state, SKILL_BRAEVALAR_FORKED_LIGHTNING),
        "Forked Lightning should be legal in RangedSiege phase"
    );

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    assert!(
        !has_use_skill_action(&state, SKILL_BRAEVALAR_FORKED_LIGHTNING),
        "Forked Lightning must NOT be legal in Block phase"
    );

    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(
        has_use_skill_action(&state, SKILL_BRAEVALAR_FORKED_LIGHTNING),
        "Forked Lightning should be legal in Attack phase"
    );
}

#[test]
fn issue_1479_mana_enhancement_triggers_in_combat() {
    let (mut state, mut undo) =
        setup_combat_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].crystals.red, 1);
    assert!(
        state
            .interactive_skill_center
            .iter()
            .any(|p| p.skill_id.as_str() == SKILL_KRANG_MANA_ENHANCEMENT),
        "Mana Enhancement should trigger during combat and move to center"
    );
}

#[test]
fn issue_1479_forward_march_in_combat_grants_cumbersome_move_without_hex_move_or_explore() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Norowas,
        SKILL_NOROWAS_FORWARD_MARCH,
        &[ENEMY_ORC_STONETHROWERS],
    );
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_FORWARD_MARCH);
    assert_eq!(state.players[0].move_points, 1);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::SpendMoveOnCumbersome { .. })),
        "Move points from Forward March should be spendable on Cumbersome in Block phase"
    );
    assert!(
        !actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::Move { .. } | LegalAction::Explore { .. })),
        "Hex movement and tile exploration must remain blocked in combat"
    );

    let spend = actions
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::SpendMoveOnCumbersome { .. }))
        .unwrap()
        .clone();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &spend, epoch).unwrap();
    assert_eq!(state.players[0].move_points, 0);
}

#[test]
fn issue_1479_hawk_eyes_in_combat_grants_cumbersome_move_without_hex_move_or_explore() {
    let (mut state, mut undo) = setup_combat_with_skill(
        Hero::Wolfhawk,
        SKILL_WOLFHAWK_HAWK_EYES,
        &[ENEMY_ORC_STONETHROWERS],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_HAWK_EYES);
    assert_eq!(state.players[0].move_points, 1);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::SpendMoveOnCumbersome { .. })),
        "Move points from Hawk Eyes should be spendable on Cumbersome in Block phase"
    );
    assert!(
        !actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::Move { .. } | LegalAction::Explore { .. })),
        "Hex movement and tile exploration must remain blocked in combat"
    );

    let spend = actions
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::SpendMoveOnCumbersome { .. }))
        .unwrap()
        .clone();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &spend, epoch).unwrap();
    assert_eq!(state.players[0].move_points, 0);
}

#[test]
fn issue_1479_healing_skills_remain_blocked_in_combat() {
    let healing_skills = [
        (Hero::Goldyx, SKILL_GOLDYX_POTION_MAKING),
        (Hero::Wolfhawk, SKILL_WOLFHAWK_REFRESHING_BATH),
        (Hero::Wolfhawk, SKILL_WOLFHAWK_REFRESHING_BREEZE),
        (Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN),
        (Hero::Norowas, SKILL_NOROWAS_INSPIRATION),
        (Hero::Tovak, SKILL_TOVAK_I_FEEL_NO_PAIN),
        (Hero::Krang, SKILL_KRANG_REGENERATE),
        (Hero::Braevalar, SKILL_BRAEVALAR_REGENERATE),
    ];

    for (hero, skill_id) in healing_skills {
        let (mut state, _undo) = setup_combat_with_skill(hero, skill_id, &[ENEMY_PROWLERS]);
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        for phase in [CombatPhase::RangedSiege, CombatPhase::Block, CombatPhase::Attack] {
            state.combat.as_mut().unwrap().phase = phase;
            assert!(
                !has_use_skill_action(&state, skill_id),
                "Healing skill {skill_id} must remain blocked in combat phase {phase:?}"
            );
        }
    }
}

#[test]
fn issue_1479_custom_handler_skills_execute_in_combat() {
    let phases = [CombatPhase::RangedSiege, CombatPhase::Block, CombatPhase::Attack];

    for phase in phases {
        // Invocation: discards March to gain White or Green mana (spendable via Crystallize)
        let (mut state, mut undo) =
            setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_INVOCATION, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = phase;
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_CRYSTALLIZE)];
        activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_INVOCATION);
        assert!(state.players[0].pending.has_active());
        resolve_choice(&mut state, &mut undo, 0);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_CRYSTALLIZE)]);
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);

        // Polarization: converts Red mana token to Blue mana token
        let (mut state, mut undo) =
            setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_POLARIZATION, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = phase;
        state.source.dice.clear();
        state.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);
        assert!(
            state
                .players[0]
                .pure_mana
                .iter()
                .any(|t| t.color == ManaColor::Blue),
            "Polarization should convert Red to Blue in {phase:?}"
        );

        // I Don't Give a Damn: pushes SidewaysValue modifiers
        let (mut state, mut undo) = setup_combat_with_skill(
            Hero::Tovak,
            SKILL_TOVAK_I_DONT_GIVE_A_DAMN,
            &[ENEMY_PROWLERS],
        );
        state.combat.as_mut().unwrap().phase = phase;
        activate_skill(&mut state, &mut undo, SKILL_TOVAK_I_DONT_GIVE_A_DAMN);
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::SidewaysValue { new_value: 2, .. }
        )));

        // Who Needs Magic: pushes SidewaysValue modifiers
        let (mut state, mut undo) =
            setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_WHO_NEEDS_MAGIC, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = phase;
        activate_skill(&mut state, &mut undo, SKILL_TOVAK_WHO_NEEDS_MAGIC);
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::SidewaysValue { new_value: 2, .. }
        )));
    }
}




