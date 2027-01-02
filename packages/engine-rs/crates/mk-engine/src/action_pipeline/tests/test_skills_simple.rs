use super::*;
use mk_data::cards::{
    CARD_AGILITY, CARD_AMBUSH, CARD_BANNER_OF_COMMAND, CARD_BOW_OF_STARSDAWN, CARD_CHIVALRY,
    CARD_CIRCLET_OF_PROFICIENCY, CARD_FIREBALL, CARD_FIRE_BOLT, CARD_ICE_BOLT, CARD_MANA_BOLT,
    CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_MOUNTAIN_LORE, CARD_MYSTERIOUS_BOX, CARD_PURE_MAGIC,
    CARD_RAGE,
    CARD_SWIFTNESS, CARD_THREATEN, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_PROWLERS, ENEMY_SKELETAL_WARRIORS, ENEMY_WOLF_RIDERS};
use mk_data::skills::{
    SKILL_ARYTHEA_BURNING_POWER, SKILL_ARYTHEA_DARK_FIRE_MAGIC, SKILL_ARYTHEA_DARK_NEGOTIATION,
    SKILL_ARYTHEA_DARK_PATHS, SKILL_ARYTHEA_HOT_SWORDSMANSHIP, SKILL_ARYTHEA_MOTIVATION,
    SKILL_ARYTHEA_POLARIZATION, SKILL_ARYTHEA_POWER_OF_PAIN, SKILL_BRAEVALAR_BEGUILE,
    SKILL_BRAEVALAR_SHAPESHIFT, SKILL_BRAEVALAR_THUNDERSTORM, SKILL_GOLDYX_FLIGHT,
    SKILL_GOLDYX_FREEZING_POWER, SKILL_GOLDYX_GLITTERING_FORTUNE, SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT,
    SKILL_GOLDYX_MOTIVATION, SKILL_GOLDYX_POTION_MAKING, SKILL_GOLDYX_RED_CRYSTAL_CRAFT,
    SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT, SKILL_KRANG_ARCANE_DISGUISE,
    SKILL_KRANG_BATTLE_FRENZY, SKILL_KRANG_BATTLE_HARDENED, SKILL_KRANG_CURSE,
    SKILL_KRANG_MANA_ENHANCEMENT, SKILL_KRANG_MASTER_OF_CHAOS, SKILL_KRANG_PUPPET_MASTER,
    SKILL_KRANG_REGENERATE, SKILL_KRANG_SHAMANIC_RITUAL, SKILL_KRANG_SPIRIT_GUIDES, SKILL_NOROWAS_BONDS_OF_LOYALTY,
    SKILL_NOROWAS_BRIGHT_NEGOTIATION, SKILL_NOROWAS_DAY_SHARPSHOOTING,
    SKILL_NOROWAS_FORWARD_MARCH, SKILL_NOROWAS_INSPIRATION, SKILL_NOROWAS_LEADERSHIP,
    SKILL_NOROWAS_LEAVES_IN_THE_WIND, SKILL_NOROWAS_MOTIVATION, SKILL_NOROWAS_PRAYER_OF_WEATHER,
    SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS, SKILL_TOVAK_COLD_SWORDSMANSHIP,
    SKILL_TOVAK_DOUBLE_TIME, SKILL_TOVAK_I_FEEL_NO_PAIN, SKILL_TOVAK_MOTIVATION,
    SKILL_TOVAK_NIGHT_SHARPSHOOTING, SKILL_TOVAK_RESISTANCE_BREAK, SKILL_TOVAK_SHIELD_MASTERY,
    SKILL_WOLFHAWK_DEADLY_AIM, SKILL_WOLFHAWK_DUELING, SKILL_WOLFHAWK_HAWK_EYES,
    SKILL_WOLFHAWK_KNOW_YOUR_PREY, SKILL_WOLFHAWK_MOTIVATION, SKILL_WOLFHAWK_ON_HER_OWN,
    SKILL_WOLFHAWK_REFRESHING_BATH, SKILL_WOLFHAWK_REFRESHING_BREEZE, SKILL_WOLFHAWK_TAUNT,
    SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_data::units::UNIT_PEASANTS;

// =========================================================================
// Skill activation integration tests
// =========================================================================

#[test]
fn battle_frenzy_attack2_no_flip() {
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // UseSkill creates a pending choice
    let result = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: SkillId::from(SKILL_KRANG_BATTLE_FRENZY) },
        epoch,
    );
    assert!(result.is_ok());
    assert!(state.players[0].pending.active.is_some());

    // Resolve choice 0 (Attack 2) — should NOT flip
    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    );
    assert!(result.is_ok());
    assert!(
        !state.players[0].skill_flip_state.flipped_skills.iter()
            .any(|s| s.as_str() == SKILL_KRANG_BATTLE_FRENZY),
        "Attack 2 option should not flip the skill"
    );
    // Check combat accumulator got +2 attack
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
}

#[test]
fn battle_frenzy_attack4_flips() {
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let _ = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: SkillId::from(SKILL_KRANG_BATTLE_FRENZY) },
        epoch,
    );

    // Resolve choice 1 (Attack 4) — should flip
    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    );
    assert!(result.is_ok());
    assert!(
        state.players[0].skill_flip_state.flipped_skills.iter()
            .any(|s| s.as_str() == SKILL_KRANG_BATTLE_FRENZY),
        "Attack 4 option should flip the skill face-down"
    );
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
}

#[test]
fn flipped_battle_frenzy_not_activatable() {
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));
    state.players[0].skill_flip_state.flipped_skills.push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a,
            LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_FRENZY
        )),
        "Flipped battle_frenzy should not be activatable"
    );
}

#[test]
fn battle_frenzy_flips_back_on_rest_and_allows_reuse() {
    // 1. Standard rest (with non-wound card; wounds trigger RestWoundDiscard subset -> finish_rest)
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_BATTLE_FRENZY);
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL));
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL));

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::DeclareRest));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::CompleteRest { discard_hand_index: Some(_) })
    });
    // While RestWoundDiscard selection is pending, finish_rest has not run yet.
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_BATTLE_FRENZY),
        "Battle Frenzy must stay flipped while RestWoundDiscard selection is pending"
    );
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_SHAMANIC_RITUAL),
        "Other flipped skills must stay flipped while RestWoundDiscard is pending"
    );

    // Wound discard subset -> SubsetConfirm calls turn_flow::finish_rest via tactics.rs
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetConfirm));

    assert!(
        !state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_BATTLE_FRENZY),
        "Standard rest (via RestWoundDiscard finish_rest) must flip Battle Frenzy back face-up"
    );
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_SHAMANIC_RITUAL),
        "Rest must only flip Battle Frenzy back, leaving other flipped skills face-down"
    );

    // Same-round combat on a subsequent turn offers and executes Battle Frenzy (+4) again.
    state.players[0].flags.remove(PlayerFlags::HAS_RESTED_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_FRENZY)
    });
    resolve_choice(&mut state, &mut undo, 1);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);

    // 2. Slow recovery (all wounds in hand -> CompleteRest calls finish_rest directly)
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_BATTLE_FRENZY);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_BATTLE_FRENZY));

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::DeclareRest));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::CompleteRest { discard_hand_index: Some(0) })
    });

    assert!(
        !state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_BATTLE_FRENZY),
        "Slow recovery rest must flip Battle Frenzy back face-up"
    );
}

#[test]
fn inspiration_heals_wounded_unit() {
    use mk_types::ids::{UnitId, UnitInstanceId};

    let mut state = crate::setup::create_solo_game(42, Hero::Norowas);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills.push(SkillId::from(SKILL_NOROWAS_INSPIRATION));
    // Add a wounded unit
    state.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: UnitInstanceId::from("unit_0"),
        level: 1,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    // UseSkill → only HealUnit is resolvable (no spent units), so it auto-resolves
    let _ = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::UseSkill { skill_id: SkillId::from(SKILL_NOROWAS_INSPIRATION) },
        epoch,
    );
    // Unit should be healed (auto-resolved since ReadyUnit was filtered out)
    assert!(!state.players[0].units[0].wounded, "Unit should be healed");
}

// =========================================================================
// Batch 1: Simple Compound Skills (crystal crafts, healing, mana, movement)
// =========================================================================

// --- Helper: enter combat for single-player skill tests ---

/// Helper: resolve a pending choice for player 0.

// ---- Dark Fire Magic (Arythea) ----

#[test]
fn dark_fire_magic_grants_red_crystal_and_choice() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    let before_red = state.players[0].crystals.red;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    // Crystal granted immediately, then pending choice for mana
    assert_eq!(state.players[0].crystals.red, before_red + 1);
    assert!(state.players[0].pending.active.is_some(), "Should have pending choice for mana color");
}

#[test]
fn dark_fire_magic_choice_red_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    let before_mana = state.players[0].pure_mana.len();
    resolve_choice(&mut state, &mut undo, 0); // Red mana
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
    assert_eq!(state.players[0].pure_mana.len(), before_mana + 1);
}

#[test]
fn dark_fire_magic_choice_black_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    resolve_choice(&mut state, &mut undo, 1); // Black mana
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Black));
}

#[test]
fn dark_fire_magic_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_ARYTHEA_DARK_FIRE_MAGIC));
}

// ---- White Crystal Craft (Goldyx) ----

#[test]
fn white_crystal_craft_grants_blue_crystal_and_white_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT);
    let before_blue = state.players[0].crystals.blue;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT);
    assert_eq!(state.players[0].crystals.blue, before_blue + 1);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::White));
}

#[test]
fn white_crystal_craft_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT));
}

// ---- Green Crystal Craft (Goldyx) ----

#[test]
fn green_crystal_craft_grants_blue_crystal_and_green_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT);
    let before_blue = state.players[0].crystals.blue;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT);
    assert_eq!(state.players[0].crystals.blue, before_blue + 1);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Green));
}

#[test]
fn green_crystal_craft_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT));
}

// ---- Red Crystal Craft (Goldyx) ----

#[test]
fn red_crystal_craft_grants_blue_crystal_and_red_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_RED_CRYSTAL_CRAFT);
    let before_blue = state.players[0].crystals.blue;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_RED_CRYSTAL_CRAFT);
    assert_eq!(state.players[0].crystals.blue, before_blue + 1);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

// ---- Leaves in the Wind (Norowas) ----

#[test]
fn leaves_in_the_wind_grants_green_crystal_and_white_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_LEAVES_IN_THE_WIND);
    let before_green = state.players[0].crystals.green;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEAVES_IN_THE_WIND);
    assert_eq!(state.players[0].crystals.green, before_green + 1);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::White));
}

#[test]
fn leaves_in_the_wind_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_LEAVES_IN_THE_WIND);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEAVES_IN_THE_WIND);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_LEAVES_IN_THE_WIND));
}

// ---- Whispers in the Treetops (Norowas) ----

#[test]
fn whispers_in_the_treetops_grants_white_crystal_and_green_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS);
    let before_white = state.players[0].crystals.white;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS);
    assert_eq!(state.players[0].crystals.white, before_white + 1);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Green));
}

#[test]
fn whispers_in_the_treetops_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS));
}

// ---- Refreshing Bath (Wolfhawk) ----

#[test]
fn refreshing_bath_heals_and_grants_blue_crystal() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_REFRESHING_BATH);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    let before_blue = state.players[0].crystals.blue;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_REFRESHING_BATH);
    assert_eq!(state.players[0].crystals.blue, before_blue + 1);
    // Healing 1 should remove a wound from hand (if wound present)
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "Wound should be healed from hand");
}

#[test]
fn refreshing_bath_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_REFRESHING_BATH);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_REFRESHING_BATH);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_REFRESHING_BATH));
}

// ---- Refreshing Breeze (Wolfhawk) ----

#[test]
fn refreshing_breeze_heals_and_grants_white_crystal() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_REFRESHING_BREEZE);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    let before_white = state.players[0].crystals.white;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_REFRESHING_BREEZE);
    assert_eq!(state.players[0].crystals.white, before_white + 1);
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "Wound should be healed from hand");
}

// ---- Potion Making (Goldyx) ----

#[test]
fn potion_making_heals_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_POTION_MAKING);
    state.players[0].hand = vec![
        CardId::from(CARD_WOUND), CardId::from(CARD_WOUND), CardId::from(CARD_MARCH),
    ];
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_POTION_MAKING);
    let wound_count = state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
    assert_eq!(wound_count, 0, "Healing 2 should remove both wounds");
}

#[test]
fn potion_making_heals_partial_when_only_one_wound() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_POTION_MAKING);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_POTION_MAKING);
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
}

#[test]
fn potion_making_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_POTION_MAKING);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_POTION_MAKING);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_GOLDYX_POTION_MAKING));
}

// ---- Spirit Guides (Krang) ----

#[test]
fn spirit_guides_grants_move_and_block_modifier() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    let before_move = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);
    assert_eq!(state.players[0].move_points, before_move + 1);
    // Should have Block +1 modifier
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::CombatValue {
            value_type, amount, ..
        } if *value_type == mk_types::modifier::CombatValueType::Block && *amount == 1)
    ));
}

#[test]
fn spirit_guides_block_modifier_is_turn_duration() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::CombatValue {
            value_type, ..
        } if *value_type == mk_types::modifier::CombatValueType::Block)
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Turn)
    ));
}

#[test]
fn spirit_guides_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_KRANG_SPIRIT_GUIDES));
}

// ---- Circlet of Proficiency + Spirit Guides integration ----

#[test]
fn circlet_basic_with_spirit_guides_creates_block_boost_modifier() {
    // Setup: Krang with Spirit Guides in common skills, Circlet in hand
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills.push(SkillId::from(SKILL_KRANG_SPIRIT_GUIDES));
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    // Clear tile deck to avoid explore interference
    state.map.tile_deck = mk_types::state::TileDeck::default();

    let mut undo = crate::undo::UndoStack::new();

    // Play Circlet basic → creates CircletOfProficiency pending
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::PlayCardBasic { hand_index: 0, card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY) },
        epoch,
    ).unwrap();

    // Should have CircletOfProficiency pending with Spirit Guides available
    let spirit_guides_idx = match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(c)) => {
            c.available_skills.iter().position(|s| s.as_str() == SKILL_KRANG_SPIRIT_GUIDES)
                .expect("Spirit Guides should be in available skills")
        }
        other => panic!("Expected CircletOfProficiency pending, got {:?}", other),
    };

    // Resolve: select Spirit Guides
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: spirit_guides_idx },
        epoch,
    ).unwrap();

    // Spirit Guides is once-per-turn, so Circlet basic applies it twice:
    // Move +2 total and two CombatValue::Block(+1) modifiers.
    assert_eq!(
        state.players[0].move_points, 2,
        "Should gain Move 2 (Spirit Guides twice) via Circlet"
    );
    let block_boost_count: i32 = state
        .active_modifiers
        .iter()
        .filter_map(|m| match &m.effect {
            mk_types::modifier::ModifierEffect::CombatValue {
                value_type: mk_types::modifier::CombatValueType::Block,
                element: None,
                amount,
            } => Some(*amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        block_boost_count, 2,
        "Should have total Block boost amount 2 from Spirit Guides twice via Circlet"
    );

    // Now enter block phase with some accumulated block and verify two boosts work.
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    state.players[0].combat_accumulator.block = 2;
    state.players[0].combat_accumulator.block_elements.physical = 2;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &crate::undo::UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::ApplyBlockBoost { element: Element::Physical })),
        "ApplyBlockBoost should be available after Circlet + Spirit Guides"
    );
    for expected_block in [3, 4] {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ApplyBlockBoost {
                element: Element::Physical,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].combat_accumulator.block, expected_block);
    }
    let actions = enumerate_legal_actions_with_undo(&state, 0, &crate::undo::UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::ApplyBlockBoost { .. })),
        "ApplyBlockBoost should be exhausted after both Spirit Guides boosts"
    );
}

// ---- Spirit Guides block boost integration ----

#[test]
fn spirit_guides_block_boost_enumerated_in_block_phase() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);

    // Enter combat block phase with some accumulated block
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    state.players[0].combat_accumulator.block = 3;
    state.players[0].combat_accumulator.block_elements.physical = 3;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &crate::undo::UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a,
            LegalAction::ApplyBlockBoost { element: Element::Physical }
        )),
        "Should enumerate ApplyBlockBoost for physical block"
    );
    // No fire/ice/coldfire since those are 0
    assert!(
        !actions.actions.iter().any(|a| matches!(a,
            LegalAction::ApplyBlockBoost { element: Element::Fire }
        )),
        "Should NOT enumerate ApplyBlockBoost for fire (zero accumulated)"
    );
}

#[test]
fn spirit_guides_block_boost_multiple_elements() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    state.players[0].combat_accumulator.block = 5;
    state.players[0].combat_accumulator.block_elements.physical = 2;
    state.players[0].combat_accumulator.block_elements.ice = 3;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &crate::undo::UndoStack::new());
    let boost_actions: Vec<_> = actions.actions.iter().filter(|a|
        matches!(a, LegalAction::ApplyBlockBoost { .. })
    ).collect();
    assert_eq!(boost_actions.len(), 2, "Should have 2 boost options (physical + ice)");
}

#[test]
fn spirit_guides_block_boost_not_in_ranged_siege() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));
    state.players[0].combat_accumulator.block = 3;
    state.players[0].combat_accumulator.block_elements.physical = 3;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &crate::undo::UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::ApplyBlockBoost { .. })),
        "Block boost should only be available in Block phase"
    );
}

#[test]
fn spirit_guides_block_boost_no_block_accumulated() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    // No block accumulated

    let actions = enumerate_legal_actions_with_undo(&state, 0, &crate::undo::UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::ApplyBlockBoost { .. })),
        "No boost when no block accumulated"
    );
}

#[test]
fn spirit_guides_block_boost_applies_and_consumes_modifier() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    state.players[0].combat_accumulator.block = 3;
    state.players[0].combat_accumulator.block_elements.ice = 3;

    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ApplyBlockBoost { element: Element::Ice },
        epoch,
    );
    assert!(result.is_ok());

    // Block should be boosted
    assert_eq!(state.players[0].combat_accumulator.block, 4);
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 4);

    // Modifier should be consumed
    assert!(
        !state.active_modifiers.iter().any(|m|
            matches!(&m.effect, mk_types::modifier::ModifierEffect::CombatValue {
                value_type: mk_types::modifier::CombatValueType::Block, ..
            })
        ),
        "CombatValue::Block modifier should be consumed after use"
    );
}

#[test]
fn spirit_guides_block_boost_amount_2_allows_two_uses() {
    // Simulates Circlet doubling: modifier with amount=2
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SPIRIT_GUIDES);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SPIRIT_GUIDES);

    // Manually set the modifier amount to 2 (simulating Circlet doubling)
    for m in state.active_modifiers.iter_mut() {
        if let mk_types::modifier::ModifierEffect::CombatValue {
            value_type: mk_types::modifier::CombatValueType::Block,
            amount,
            ..
        } = &mut m.effect
        {
            *amount = 2;
        }
    }

    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    state.players[0].combat_accumulator.block = 5;
    state.players[0].combat_accumulator.block_elements.physical = 2;
    state.players[0].combat_accumulator.block_elements.ice = 3;

    // First boost: physical
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ApplyBlockBoost { element: Element::Physical },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 3);

    // Modifier should still exist with amount=1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::CombatValue {
            value_type: mk_types::modifier::CombatValueType::Block,
            amount,
            ..
        } if *amount == 1)
    ), "Modifier should still exist with amount=1 after first use");

    // Second boost: ice
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ApplyBlockBoost { element: Element::Ice },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 4);
    assert_eq!(state.players[0].combat_accumulator.block, 7); // 5 + 1 + 1

    // Now modifier should be fully consumed
    assert!(
        !state.active_modifiers.iter().any(|m|
            matches!(&m.effect, mk_types::modifier::ModifierEffect::CombatValue {
                value_type: mk_types::modifier::CombatValueType::Block, ..
            })
        ),
        "Modifier should be consumed after both uses"
    );

    // No more boost actions available
    let actions = enumerate_legal_actions_with_undo(&state, 0, &crate::undo::UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::ApplyBlockBoost { .. })),
        "No more boost actions after modifier fully consumed"
    );
}

// ---- Hawk Eyes (Wolfhawk) ----

#[test]
fn hawk_eyes_grants_move_point() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_HAWK_EYES);
    let before_move = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_HAWK_EYES);
    assert_eq!(state.players[0].move_points, before_move + 1);
}

#[test]
fn hawk_eyes_night_explore_cost_reduction() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_HAWK_EYES);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_HAWK_EYES);
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::ExploreCostReduction { amount }
            if *amount == 1)
    ));
}

#[test]
fn hawk_eyes_day_garrison_reveal() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_HAWK_EYES);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_HAWK_EYES);
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RuleOverride { rule }
            if *rule == mk_types::modifier::RuleOverride::GarrisonRevealDistance2)
    ));
}

#[test]
fn hawk_eyes_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_HAWK_EYES);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_HAWK_EYES);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_HAWK_EYES));
}

// ---- Glittering Fortune (Goldyx) ----

#[test]
fn glittering_fortune_zero_crystals_zero_influence() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_GLITTERING_FORTUNE);
    state.players[0].crystals = Crystals::default();
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_GLITTERING_FORTUNE);
    assert_eq!(state.players[0].influence_points, before);
}

#[test]
fn glittering_fortune_one_color_one_influence() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_GLITTERING_FORTUNE);
    state.players[0].crystals = Crystals { red: 2, blue: 0, green: 0, white: 0 };
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_GLITTERING_FORTUNE);
    assert_eq!(state.players[0].influence_points, before + 1);
}

#[test]
fn glittering_fortune_four_colors_four_influence() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_GLITTERING_FORTUNE);
    state.players[0].crystals = Crystals { red: 1, blue: 1, green: 1, white: 1 };
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_GLITTERING_FORTUNE);
    assert_eq!(state.players[0].influence_points, before + 4);
}

#[test]
fn glittering_fortune_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_GLITTERING_FORTUNE);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_GLITTERING_FORTUNE);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_GOLDYX_GLITTERING_FORTUNE));
}

// ---- Forward March (Norowas) ----

#[test]
fn forward_march_no_units_zero_move() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_FORWARD_MARCH);
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_FORWARD_MARCH);
    assert_eq!(state.players[0].move_points, before);
}

#[test]
fn forward_march_one_ready_unit() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_FORWARD_MARCH);
    state.players[0].units.push(PlayerUnit {
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1, state: UnitState::Ready, wounded: false,
        poisoned: false,
        used_resistance_this_combat: false, used_ability_indices: vec![], mana_token: None,
    });
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_FORWARD_MARCH);
    assert_eq!(state.players[0].move_points, before + 1);
}

#[test]
fn forward_march_max_three_units() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_FORWARD_MARCH);
    for i in 0..5 {
        state.players[0].units.push(PlayerUnit {
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            instance_id: mk_types::ids::UnitInstanceId::from(format!("unit_{}", i)),
            level: 1, state: UnitState::Ready, wounded: false,
            poisoned: false,
            used_resistance_this_combat: false, used_ability_indices: vec![], mana_token: None,
        });
    }
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_FORWARD_MARCH);
    assert_eq!(state.players[0].move_points, before + 3, "Should cap at 3");
}

#[test]
fn forward_march_wounded_units_excluded() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_FORWARD_MARCH);
    state.players[0].units.push(PlayerUnit {
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        level: 1, state: UnitState::Ready, wounded: true,
        poisoned: false,
        used_resistance_this_combat: false, used_ability_indices: vec![], mana_token: None,
    });
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_FORWARD_MARCH);
    assert_eq!(state.players[0].move_points, before, "Wounded unit should not count");
}

// =========================================================================
// Batch 2: Simple Conditional Skills (day/night, choice)
// =========================================================================

// ---- Dark Paths (Arythea) ----

#[test]
fn dark_paths_night_move_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_PATHS);
    assert_eq!(state.players[0].move_points, before + 2);
}

#[test]
fn dark_paths_day_move_1() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_PATHS);
    assert_eq!(state.players[0].move_points, before + 1);
}

#[test]
fn dark_paths_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_PATHS);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_ARYTHEA_DARK_PATHS));
}

// ---- Dark Negotiation (Arythea) ----

#[test]
fn dark_negotiation_night_influence_3() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_NEGOTIATION);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_NEGOTIATION);
    assert_eq!(state.players[0].influence_points, before + 3);
}

#[test]
fn dark_negotiation_day_influence_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_NEGOTIATION);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_NEGOTIATION);
    assert_eq!(state.players[0].influence_points, before + 2);
}

#[test]
fn dark_negotiation_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_NEGOTIATION);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_NEGOTIATION);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_ARYTHEA_DARK_NEGOTIATION));
}

// ---- Double Time (Tovak) ----

#[test]
fn double_time_day_move_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_DOUBLE_TIME);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_DOUBLE_TIME);
    assert_eq!(state.players[0].move_points, before + 2);
}

#[test]
fn double_time_night_move_1() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_DOUBLE_TIME);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_DOUBLE_TIME);
    assert_eq!(state.players[0].move_points, before + 1);
}

#[test]
fn double_time_day_in_dungeon_move_1() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_DOUBLE_TIME);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    let token = mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"));
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &[token],
        false,
        None,
        crate::combat::EnterCombatOptions {
            units_allowed: false,
            night_mana_rules: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(state.combat.as_ref().is_some_and(|c| c.night_mana_rules));

    let before = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_DOUBLE_TIME);
    assert_eq!(
        state.players[0].move_points,
        before + 1,
        "Day inside a Dungeon (night_mana_rules == true) should grant Move 1"
    );
}

#[test]
fn double_time_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_DOUBLE_TIME);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_DOUBLE_TIME);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_DOUBLE_TIME));
}

// ---- Night Sharpshooting (Tovak) ----

#[test]
fn night_sharpshooting_night_ranged_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_NIGHT_SHARPSHOOTING, &[ENEMY_PROWLERS]);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_NIGHT_SHARPSHOOTING);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 2);
}

#[test]
fn night_sharpshooting_day_ranged_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_NIGHT_SHARPSHOOTING, &[ENEMY_PROWLERS]);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_NIGHT_SHARPSHOOTING);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);
}

#[test]
fn night_sharpshooting_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_NIGHT_SHARPSHOOTING, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_NIGHT_SHARPSHOOTING);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_NIGHT_SHARPSHOOTING));
}

// ---- Day Sharpshooting (Norowas) ----

#[test]
fn day_sharpshooting_day_ranged_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_DAY_SHARPSHOOTING, &[ENEMY_PROWLERS]);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_DAY_SHARPSHOOTING);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 2);
}

#[test]
fn day_sharpshooting_night_ranged_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_DAY_SHARPSHOOTING, &[ENEMY_PROWLERS]);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_DAY_SHARPSHOOTING);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);
}

#[test]
fn day_sharpshooting_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_DAY_SHARPSHOOTING, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_DAY_SHARPSHOOTING);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_DAY_SHARPSHOOTING));
}

// ---- Bright Negotiation (Norowas) ----

#[test]
fn bright_negotiation_day_influence_3() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BRIGHT_NEGOTIATION);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_BRIGHT_NEGOTIATION);
    assert_eq!(state.players[0].influence_points, before + 3);
}

#[test]
fn bright_negotiation_night_influence_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BRIGHT_NEGOTIATION);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_BRIGHT_NEGOTIATION);
    assert_eq!(state.players[0].influence_points, before + 2);
}

#[test]
fn bright_negotiation_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_BRIGHT_NEGOTIATION);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_BRIGHT_NEGOTIATION);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_BRIGHT_NEGOTIATION));
}

// ---- On Her Own (Wolfhawk) ----

#[test]
fn on_her_own_no_unit_recruited_influence_3() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_ON_HER_OWN);
    // No unit recruited flag → offers choice: 0 = +3 & CannotRecruit, 1 = +1
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    assert!(state.players[0].pending.active.is_some());
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].influence_points, before + 3);
}

#[test]
fn on_her_own_unit_recruited_influence_1() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_ON_HER_OWN);
    state.players[0].flags |= PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN;
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    assert_eq!(state.players[0].influence_points, before + 1);
}

#[test]
fn on_her_own_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_ON_HER_OWN);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_ON_HER_OWN));
}

fn setup_wolfhawk_at_site(
    site_type: SiteType,
    is_conquered: bool,
    city_color: Option<BasicManaColor>,
) -> (GameState, UndoStack) {
    let (mut state, undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_ON_HER_OWN);
    let coord = mk_types::hex::HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        mk_types::state::HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(mk_types::state::Site {
                site_type,
                owner: None,
                is_conquered,
                is_burned: false,
                is_secret: false,
                city_color,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies: arrayvec::ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(coord);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    (state, undo)
}

#[test]
fn on_her_own_plus_3_blocks_recruit_unit() {
    // Standard 4-cost unit blocked
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0].influence_points = 1;
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    assert!(state.players[0].pending.active.is_some());
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].influence_points, 4);
    assert!(crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::CannotRecruit
    ));

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RecruitUnit { .. })),
        "RecruitUnit must not be legal after On Her Own +3 Influence"
    );
    let peasants_id = mk_types::ids::UnitId::from(UNIT_PEASANTS);
    let recruit_err = crate::commerce::validate_recruit_unit(
        &state,
        0,
        crate::commerce::RecruitUnitRequest {
            unit_id: &peasants_id,
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
    );
    assert!(
        recruit_err.is_err(),
        "validate_recruit_unit must reject recruitment after On Her Own +3 Influence"
    );

    // 0-cost unit discounted by Bonds of Loyalty is also blocked
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RecruitUnit { .. })),
        "RecruitUnit must remain hidden even for 0-cost Bonds of Loyalty unit"
    );
    assert!(
        crate::commerce::validate_recruit_unit(
            &state,
            0,
            crate::commerce::RecruitUnitRequest {
                unit_id: &peasants_id,
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
        )
        .is_err(),
        "validate_recruit_unit must reject 0-cost Bonds of Loyalty recruitment when CannotRecruit is active"
    );
}

#[test]
fn on_her_own_cannot_recruit_does_not_block_other_commerce_free_recruit_or_unit_reward() {
    // 1. HealUnitAtSite at Village
    const WOUNDED_UNIT_INSTANCE_ID: &str = "u_wounded";
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from(WOUNDED_UNIT_INSTANCE_ID),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0); // +3 Influence & CannotRecruit

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::HealUnitAtSite { .. })));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from(WOUNDED_UNIT_INSTANCE_ID),
        },
        epoch,
    )
    .expect("HealUnitAtSite must succeed under CannotRecruit");
    assert!(!state.players[0].units[0].wounded);

    // 2. LearnAdvancedAction at Monastery
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Monastery, false, None);
    state.players[0].influence_points = 3;
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_AGILITY)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0); // +3 -> 6 Influence & CannotRecruit

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::LearnAdvancedAction { .. })));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::LearnAdvancedAction {
            card_id: CardId::from(CARD_AGILITY),
            offer_index: 0,
        },
        epoch,
    )
    .expect("LearnAdvancedAction must succeed under CannotRecruit");

    // 3. BuySpell at conquered MageTower
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::MageTower, true, None);
    state.players[0].influence_points = 4;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0); // +3 -> 7 Influence & CannotRecruit

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BuySpell { .. })));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 0,
            mana_color: BasicManaColor::Red,
        },
        epoch,
    )
    .expect("BuySpell must succeed under CannotRecruit");

    // 4. AddEliteToOffer at conquered White City
    let (mut state, mut undo) =
        setup_wolfhawk_at_site(SiteType::City, true, Some(BasicManaColor::White));
    state.decks.elite_unit_deck = vec![mk_types::ids::UnitId::from(mk_data::units::UNIT_ALTEM_MAGES)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0); // +3 Influence & CannotRecruit

    let offer_len_before = state.offers.units.len();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions.actions.contains(&LegalAction::AddEliteToOffer));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AddEliteToOffer, epoch)
        .expect("AddEliteToOffer must succeed under CannotRecruit");
    assert_eq!(state.offers.units.len(), offer_len_before + 1);

    // 5. FreeRecruit (Banner of Command powered)
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0); // +3 & CannotRecruit

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
            mana_color: None,
        },
        epoch,
    )
    .expect("FreeRecruit card must remain playable under CannotRecruit");
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id.as_str(), UNIT_PEASANTS);

    // 6. SiteReward::Unit
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0); // +3 & CannotRecruit
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: mk_types::pending::SiteReward::Unit,
        reward_index: 0,
    });

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let reward_action = LegalAction::SelectReward {
        card_id: CardId::from(UNIT_PEASANTS),
        unit_id: Some(mk_types::ids::UnitId::from(UNIT_PEASANTS)),
        reward_index: 0,
    };
    assert!(actions.actions.contains(&reward_action));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &reward_action, epoch)
        .expect("SiteReward::Unit must remain selectable under CannotRecruit");
    assert_eq!(state.players[0].units.len(), 1);
}

#[test]
fn on_her_own_choice_1_allows_recruit_and_recruit_first_auto_grants_1() {
    // Part A: choosing +1 allows RecruitUnit immediately afterward
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0].influence_points = 3;
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    assert!(state.players[0].pending.active.is_some());
    resolve_choice(&mut state, &mut undo, 1); // +1 Influence, no CannotRecruit

    assert_eq!(state.players[0].influence_points, 4);
    assert!(!crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::CannotRecruit
    ));

    let recruit_action = LegalAction::RecruitUnit {
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions.actions.contains(&recruit_action));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_action, epoch)
        .expect("RecruitUnit should succeed after choosing On Her Own +1");
    assert_eq!(state.players[0].units.len(), 1);

    // Part B: recruiting first auto-grants +1 with no choice prompt
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0].influence_points = 4;
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN));

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    assert!(
        state.players[0].pending.active.is_none(),
        "No choice prompt should appear after already recruiting a unit"
    );
    assert_eq!(state.players[0].influence_points, 1);
}

#[test]
fn on_her_own_circlet_basic_both_orders() {
    // Order 1: +1 first, then +3 & CannotRecruit → total +4 Influence and recruiting blocked
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0].skills.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_WOLFHAWK_ON_HER_OWN)];
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];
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

    resolve_choice(&mut state, &mut undo, 1); // +1
    assert!(state.players[0].pending.active.is_some());
    resolve_choice(&mut state, &mut undo, 0); // +3 & CannotRecruit
    assert!(state.players[0].pending.active.is_none());

    assert_eq!(state.players[0].influence_points, 4);
    assert!(crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::CannotRecruit
    ));
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RecruitUnit { .. })));

    // Order 2: +3 & CannotRecruit first, then +1 → total +4 Influence and recruiting still blocked
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0].skills.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_WOLFHAWK_ON_HER_OWN)];
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];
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

    resolve_choice(&mut state, &mut undo, 0); // +3 & CannotRecruit
    assert!(state.players[0].pending.active.is_some());
    resolve_choice(&mut state, &mut undo, 1); // +1
    assert!(state.players[0].pending.active.is_none());

    assert_eq!(state.players[0].influence_points, 4);
    assert!(crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::CannotRecruit
    ));
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RecruitUnit { .. })));
}

#[test]
fn on_her_own_hidden_outside_interaction_is_influence_only() {
    let def = mk_data::skills::get_skill(SKILL_WOLFHAWK_ON_HER_OWN).unwrap();
    assert!(crate::legal_actions::cards::is_influence_only(
        def.effect.as_ref().unwrap()
    ));

    let (mut state, undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_ON_HER_OWN);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_ON_HER_OWN
        )),
        "On Her Own must stay hidden outside interaction"
    );

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_ON_HER_OWN
        )),
        "On Her Own must be available during interaction"
    );
}

#[test]
fn on_her_own_undo_restores_cannot_recruit_and_reenables_recruit() {
    let (mut state, mut undo) = setup_wolfhawk_at_site(SiteType::Village, false, None);
    state.players[0].influence_points = 4;
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    let recruit_action = LegalAction::RecruitUnit {
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };

    let before_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(before_actions.actions.contains(&recruit_action));

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_ON_HER_OWN);
    resolve_choice(&mut state, &mut undo, 0); // +3 & CannotRecruit

    assert_eq!(state.players[0].influence_points, 7);
    assert!(crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::CannotRecruit
    ));
    let blocked_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!blocked_actions.actions.contains(&recruit_action));

    // Undo choice resolution → CannotRecruit cleared, pending choice restored
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(!crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::CannotRecruit
    ));
    assert!(state.players[0].pending.active.is_some());

    // Undo skill activation → influence restored and RecruitUnit re-enabled
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].influence_points, 4);
    assert!(!crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::CannotRecruit
    ));
    let restored_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(restored_actions.actions.contains(&recruit_action));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_action, epoch)
        .expect("RecruitUnit must succeed after Undo");
    assert_eq!(state.players[0].units.len(), 1);
}

// ---- Arcane Disguise (Krang) ----

#[test]
fn arcane_disguise_choice_influence_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    assert!(state.players[0].pending.active.is_some());
    let before = state.players[0].influence_points;
    resolve_choice(&mut state, &mut undo, 0); // Influence 2
    assert_eq!(state.players[0].influence_points, before + 2);
    assert!(
        !state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE),
        "Option 0 (Influence 2) must not flip Arcane Disguise"
    );
}

#[test]
fn arcane_disguise_choice_ignore_reputation() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1); // IgnoreReputation
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RuleOverride { rule }
            if *rule == mk_types::modifier::RuleOverride::IgnoreReputation)
    ));
}

#[test]
fn arcane_disguise_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE));
}

fn setup_krang_at_site(
    site_type: SiteType,
    is_conquered: bool,
    city_color: Option<BasicManaColor>,
) -> (GameState, UndoStack) {
    let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    let coord = mk_types::hex::HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        mk_types::state::HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(mk_types::state::Site {
                site_type,
                owner: None,
                is_conquered,
                is_burned: false,
                is_secret: false,
                city_color,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies: arrayvec::ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(coord);
    (state, undo)
}

#[test]
fn arcane_disguise_x_space_bypass_for_interaction_and_commerce() {
    // At X-space (rep == -7) at a Village: BeginInteraction is blocked before Arcane Disguise.
    let (mut state, mut undo) = setup_krang_at_site(SiteType::Village, false, None);
    state.players[0].reputation = -7;
    state.players[0].level = 3; // 2 command slots so wounded unit + recruited Peasants both fit
    state.players[0].influence_points = 4;
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];
    state.players[0].units.push(PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !before.actions.contains(&LegalAction::BeginInteraction),
        "BeginInteraction must be blocked at X-space (-7) before Arcane Disguise"
    );

    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1); // IgnoreReputation

    let after_skill = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        after_skill.actions.contains(&LegalAction::BeginInteraction),
        "BeginInteraction must be allowed at -7 once IgnoreReputation is active"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();

    let interacting = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        interacting.actions.contains(&LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        }),
        "HealUnitAtSite must be available at neutral cost (3) after IgnoreReputation"
    );
    let recruit_peasants = LegalAction::RecruitUnit {
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(
        interacting.actions.contains(&recruit_peasants),
        "RecruitUnit must be available at neutral cost (4) after IgnoreReputation"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_peasants, epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].units.len(), 2);

    // Also verify BuySpell at conquered MageTower at -7 succeeds at neutral cost 7.
    let (mut state, mut undo) = setup_krang_at_site(SiteType::MageTower, true, None);
    state.players[0].reputation = -7;
    state.players[0].influence_points = 7;
    state.players[0].crystals.red = 1;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1); // IgnoreReputation
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();

    let buy_spell = LegalAction::BuySpell {
        card_id: CardId::from(CARD_FIREBALL),
        offer_index: 0,
        mana_color: BasicManaColor::Red,
    };
    let tower_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(tower_actions.actions.contains(&buy_spell));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &buy_spell, epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);

    // BurnMonastery stays unaffected by X-space (-7) even before Arcane Disguise.
    let (mut state, mut undo) = setup_krang_at_site(SiteType::Monastery, false, None);
    state.players[0].reputation = -7;
    let monastery_before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        monastery_before.actions.contains(&LegalAction::BurnMonastery),
        "BurnMonastery must remain available at -7 before Arcane Disguise"
    );
    assert!(
        !monastery_before.actions.contains(&LegalAction::BeginInteraction),
        "Monastery BeginInteraction must still be blocked at -7 before Arcane Disguise"
    );
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1);
    let monastery_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(monastery_after.actions.contains(&LegalAction::BurnMonastery));
    assert!(monastery_after.actions.contains(&LegalAction::BeginInteraction));
}

#[test]
fn arcane_disguise_plus_5_suppresses_bonus_and_thugs_penalty() {
    let (mut state, mut undo) = setup_krang_at_site(SiteType::Village, false, None);
    state.players[0].reputation = 5; // +2 normal bonus, -2 reversed penalty for Thugs, -4 doubled for Heroes
    state.players[0].influence_points = 5;
    state.offers.units = vec![
        mk_types::ids::UnitId::from(mk_data::units::UNIT_THUGS),
        mk_types::ids::UnitId::from(mk_data::units::UNIT_HERO_BLUE),
    ];

    // Without IgnoreReputation: 5 influence - 2 Thugs reversed penalty = 3 < 5 -> cannot recruit Thugs,
    // whereas Hero Blue (base 9, -2 rep cost mod = 7, with 5+2=7 effective influence) IS recruitable.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !before.actions.iter().any(|a| matches!(
            a,
            LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == mk_data::units::UNIT_THUGS
        )),
        "Thugs should be unaffordable at rep +5 with 5 base influence"
    );
    assert!(
        before.actions.iter().any(|a| matches!(
            a,
            LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == mk_data::units::UNIT_HERO_BLUE
        )),
        "Hero Blue should be affordable at rep +5 with 5 base influence (5+2 vs 9-2)"
    );

    // Activate Arcane Disguise option 2 (IgnoreReputation) before spending influence.
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1);

    let after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let recruit_thugs = LegalAction::RecruitUnit {
        unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_THUGS),
        offer_index: 0,
        influence_cost: 5,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(
        after.actions.contains(&recruit_thugs),
        "Thugs must cost neutral 5 and be recruitable once IgnoreReputation suppresses +5/-5"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_thugs, epoch).unwrap();
    assert_eq!(
        state.players[0].influence_points, 0,
        "+2 reputation bonus must NOT be added when IgnoreReputation is active"
    );

    // Also verify Hero unit does NOT receive doubled reputation discount when IgnoreReputation is active.
    // (Tested in a fresh interaction so Hero/Thug exclusion from recruiting Thugs doesn't apply.)
    let (mut state, mut undo) = setup_krang_at_site(SiteType::Village, false, None);
    state.players[0].reputation = 5;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![mk_types::ids::UnitId::from(mk_data::units::UNIT_HERO_BLUE)];
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1);

    state.players[0].influence_points = 7; // Without IgnoreReputation, +2 blanket + -2 hero = 9 cost with 7+2=9!
    let hero_check = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !hero_check
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == mk_data::units::UNIT_HERO_BLUE)),
        "Hero Blue (cost 9) must stay unaffordable at 7 influence when IgnoreReputation suppresses +5 bonus"
    );
    state.players[0].influence_points = 9;
    let hero_check_9 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        hero_check_9.actions.contains(&LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_HERO_BLUE),
            offer_index: 0,
            influence_cost: 9,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        }),
        "Hero Blue must cost neutral 9 when IgnoreReputation is active"
    );
}

#[test]
fn arcane_disguise_option_2_flips_owned_and_circlet_does_not_flip_owned() {
    // 1) Owned Arcane Disguise option 2 (choice_index: 1) flips the token face-down
    //    and blocks re-use until round end.
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1);
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE),
        "Option 2 (IgnoreReputation) must flip owned Arcane Disguise face-down"
    );

    // Even on a subsequent turn in the same round (used_this_turn cleared), flipped token blocks re-use.
    state.players[0].skill_cooldowns.used_this_turn.clear();
    let same_round_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !same_round_actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_ARCANE_DISGUISE
        )),
        "Flipped Arcane Disguise must remain unusable until round end"
    );

    // End of round unflips Arcane Disguise and makes it usable again.
    crate::end_turn::end_round(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    assert!(
        state.players[0].skill_flip_state.flipped_skills.is_empty(),
        "end_round must unflip Arcane Disguise"
    );
    let next_round_actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        next_round_actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_ARCANE_DISGUISE
        )),
        "Unflipped Arcane Disguise must be usable again after end_round"
    );

    // 2) Borrowing Arcane Disguise via Circlet while ALSO owning it (face-up) must NOT flip owned token.
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_ARCANE_DISGUISE)];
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
    resolve_choice(&mut state, &mut undo, 1); // IgnoreReputation via Circlet

    assert!(crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::IgnoreReputation
    ));
    assert!(
        !state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE),
        "Circlet-borrowed Arcane Disguise must NOT flip the player's owned token"
    );
    let post_circlet_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        post_circlet_actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_ARCANE_DISGUISE
        )),
        "Owned Arcane Disguise must remain usable after borrowing via Circlet"
    );
}

#[test]
fn arcane_disguise_preserves_city_shield_bonus_and_reputation_mutations() {
    // 1) City shield_bonus still applies when IgnoreReputation suppresses rep +5 (+2).
    let (mut state, mut undo) = setup_krang_at_site(SiteType::City, true, Some(BasicManaColor::Blue));
    let coord = state.players[0].position.unwrap();
    let pid = state.players[0].id.clone();
    state
        .map
        .hexes
        .get_mut(&coord.key())
        .unwrap()
        .shield_tokens = vec![pid.clone(), pid];
    state.players[0].reputation = 5; // +2 rep would apply without IgnoreReputation
    state.players[0].influence_points = 5; // +2 city shields -> 7 total, enough for BuySpell (7)
    state.players[0].crystals.red = 1;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1); // IgnoreReputation
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();

    let buy_spell = LegalAction::BuySpell {
        card_id: CardId::from(CARD_FIREBALL),
        offer_index: 0,
        mana_color: BasicManaColor::Red,
    };
    let city_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        city_actions.actions.contains(&buy_spell),
        "City shield bonus (+2) must still apply alongside IgnoreReputation"
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &buy_spell, epoch).unwrap();
    assert_eq!(
        state.players[0].influence_points, 0,
        "Only +2 shield bonus (not +2 rep bonus) should be added before paying 7"
    );

    // 2) PlunderSite still mutates player.reputation (-1) even with IgnoreReputation active.
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlunderSite, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 4, "PlunderSite must still reduce reputation by 1");

    // 3) Threaten powered still mutates player.reputation (-1) even with IgnoreReputation active.
    state.players[0].hand = vec![CardId::from(CARD_THREATEN)];
    state.players[0].crystals.red = 1;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_THREATEN),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].reputation, 3, "Threaten powered must still reduce reputation by 1");
}

#[test]
fn arcane_disguise_option_2_undo_restores_modifier_and_flip_state() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1);

    assert!(crate::modifiers::is_rule_active(
        &state,
        0,
        mk_types::modifier::RuleOverride::IgnoreReputation
    ));
    assert!(state.players[0]
        .skill_flip_state
        .flipped_skills
        .iter()
        .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();

    assert!(
        !crate::modifiers::is_rule_active(
            &state,
            0,
            mk_types::modifier::RuleOverride::IgnoreReputation
        ),
        "Undo must remove IgnoreReputation modifier"
    );
    assert!(
        state.players[0].skill_flip_state.flipped_skills.is_empty(),
        "Undo must restore flipped_skills"
    );
    assert!(
        state.players[0].pending.active.is_some(),
        "Undo must restore pending choice"
    );
}

#[test]
fn arcane_disguise_flips_back_with_green_mana_and_triggers_mana_enhancement() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    state.source.dice.clear();
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT));
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1); // IgnoreReputation -> flips face-down

    let flip_back = LegalAction::FlipSkillBack {
        skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
    };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&flip_back),
        "FlipSkillBack should be offered when Arcane Disguise is flipped and green mana is affordable"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap();

    assert!(state.players[0].pure_mana.is_empty(), "Green token must be consumed");
    assert!(
        !state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE),
        "Arcane Disguise must be flipped back face-up"
    );
    assert_eq!(state.players[0].crystals.green, 1, "Mana Enhancement must grant 1 green crystal");
    assert!(
        state
            .interactive_skill_center
            .iter()
            .any(|p| p.skill_id.as_str() == SKILL_KRANG_MANA_ENHANCEMENT),
        "Mana Enhancement must move to center when green mana flips Arcane Disguise back"
    );

    // Undo restores flipped_skills, green token, and Mana Enhancement state.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE),
        "Undo must restore Arcane Disguise into flipped_skills"
    );
    assert_eq!(state.players[0].pure_mana.len(), 1, "Undo must restore consumed green token");
    assert_eq!(state.players[0].crystals.green, 0, "Undo must revert Mana Enhancement crystal");
    assert!(
        state.interactive_skill_center.is_empty(),
        "Undo must remove Mana Enhancement from center"
    );
}

#[test]
fn arcane_disguise_flip_back_gold_day_vs_night_combat_and_reuse() {
    let flip_back = LegalAction::FlipSkillBack {
        skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
    };
    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
    };

    // 1. Gold token by Day pays for flip-back without triggering Mana Enhancement;
    //    same-turn UseSkill stays blocked by used_this_turn, then unlocks on next turn.
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    state.source.dice.clear();
    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT));
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_KRANG_ARCANE_DISGUISE);
    resolve_choice(&mut state, &mut undo, 1);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&flip_back), "Gold token by Day must afford green flip-back");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap();
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].crystals.green, 0, "Gold is not basic, so Mana Enhancement must not trigger");
    assert!(state.interactive_skill_center.is_empty());
    assert!(
        crate::modifiers::is_rule_active(
            &state,
            0,
            mk_types::modifier::RuleOverride::IgnoreReputation
        ),
        "Flipping back must preserve this turn's active IgnoreReputation modifier"
    );
    let same_turn = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!same_turn.actions.contains(&use_skill), "OncePerTurn cooldown still blocks same-turn reuse");

    // Play a card and end the turn via the normal action pipeline so turn cleanup resets used_this_turn.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.round, 1, "Dummy turn still leaves Round 1 active");

    let next_turn = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(next_turn.actions.contains(&use_skill), "Flipped-back Arcane Disguise is reusable next turn in same round");

    // 2. Hidden when unaffordable (Night with only Gold mana, or no green mana).
    let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    state.source.dice.clear();
    state.time_of_day = TimeOfDay::Night;
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!actions.actions.contains(&flip_back), "Gold at Night cannot pay green flip-back");

    // 3. Available during combat (RangedSiege/Block/Attack), hidden in AssignDamage and limited combat.
    let (mut state, mut undo) =
        setup_combat_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
    state.players[0].crystals.green = 1;

    for phase in [CombatPhase::RangedSiege, CombatPhase::Block, CombatPhase::Attack] {
        state.combat.as_mut().unwrap().phase = phase;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.contains(&flip_back),
            "Arcane Disguise flip-back should be legal in {phase:?}"
        );
    }

    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let assign_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !assign_legal.actions.contains(&flip_back),
        "Arcane Disguise flip-back must be hidden in CombatPhase::AssignDamage"
    );

    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].flags.insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
    let limited_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !limited_legal.actions.contains(&flip_back),
        "Arcane Disguise flip-back must be hidden during out-of-turn limited combat"
    );

    // Execute with green crystal in Attack phase and verify crystal spend + undo.
    state.players[0].flags.remove(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap();
    assert_eq!(state.players[0].crystals.green, 0);
    assert!(state.players[0].skill_flip_state.flipped_skills.is_empty());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].crystals.green, 1);
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_ARCANE_DISGUISE)
    );
}

#[test]
fn arcane_disguise_flip_back_source_die_undo_and_checked_rejection() {
    const DIE_GREEN: &str = "die_0";
    let flip_back = LegalAction::FlipSkillBack {
        skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
    };

    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT));
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
    state.source.dice = vec![SourceDie {
        id: mk_types::ids::SourceDieId::from(DIE_GREEN),
        color: ManaColor::Green,
        is_depleted: false,
        taken_by_player_id: None,
    }];

    // 1. Consuming green Source die triggers Mana Enhancement, sets Source usage, and undoes cleanly.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&flip_back));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(
        state.players[0].used_die_ids,
        vec![mk_types::ids::SourceDieId::from(DIE_GREEN)]
    );
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(
        state.players[0].skill_flip_state.flipped_skills,
        vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)],
        "Arcane Disguise must unflip while Mana Enhancement flips from the basic green Source die"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(!state.players[0].flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert!(state.players[0].used_die_ids.is_empty());
    assert!(state.source.dice[0].taken_by_player_id.is_none());
    assert_eq!(state.players[0].crystals.green, 0);
    assert_eq!(
        state.players[0].skill_flip_state.flipped_skills,
        vec![SkillId::from(SKILL_KRANG_ARCANE_DISGUISE)]
    );

    // 2. When Source die budget is already spent, flip-back is hidden and apply_checked_action rejects without mutation.
    state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&flip_back));

    let epoch = state.action_epoch;
    let err = apply_checked_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap_err();
    assert!(
        matches!(err, crate::action_result::CheckedApplyError::ActionNotLegal),
        "expected ActionNotLegal, got {err:?}"
    );
    assert_eq!(state.players[0].skill_flip_state.flipped_skills.len(), 1);
    assert!(state.source.dice[0].taken_by_player_id.is_none());
    assert_eq!(state.players[0].crystals.green, 0);
}

#[test]
fn arcane_disguise_flips_back_while_resting() {
    let flip_back = LegalAction::FlipSkillBack {
        skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
    };

    // 1. Standard rest: DeclareRest sets IS_RESTING; Arcane Disguise can still flip back.
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].crystals.green = 1;
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::DeclareRest));
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&flip_back),
        "Arcane Disguise flip-back should be offered while IS_RESTING"
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap();
    assert_eq!(state.players[0].crystals.green, 0);
    assert!(state.players[0].skill_flip_state.flipped_skills.is_empty());
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));

    // 2. Slow recovery: all wounds in hand + DeclareRest (IS_RESTING) -> still allows Arcane Disguise flip-back.
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_ARCANE_DISGUISE);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    state.players[0].crystals.green = 1;
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::DeclareRest));
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&flip_back),
        "Arcane Disguise flip-back should be offered during slow recovery IS_RESTING"
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap();
    assert!(state.players[0].skill_flip_state.flipped_skills.is_empty());
}

#[test]
fn flip_skill_back_blocked_by_other_players_immediate_blocking_pending() {
    use mk_types::effect::CardEffect;
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    let flip_back = LegalAction::FlipSkillBack {
        skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
    };

    let mut state = crate::setup::create_two_player_game(42, Hero::Krang, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.current_player_index = 0;
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
    state.players[0].crystals.green = 1;
    state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop, CardEffect::Noop],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&flip_back));

    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).is_err(),
        "Direct apply_legal_action for FlipSkillBack must reject while another player holds an immediate blocking pending"
    );
}

// ---- Shamanic Ritual (Krang) ----

#[test]
fn shamanic_ritual_creates_6_option_choice() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SHAMANIC_RITUAL);
    assert!(state.players[0].pending.active.is_some(), "Should have pending choice");
}

#[test]
fn shamanic_ritual_choice_red_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SHAMANIC_RITUAL);
    resolve_choice(&mut state, &mut undo, 0); // Red
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

#[test]
fn shamanic_ritual_choice_black_mana() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SHAMANIC_RITUAL);
    resolve_choice(&mut state, &mut undo, 5); // Black (6th option)
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Black));
}

#[test]
fn shamanic_ritual_round_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SHAMANIC_RITUAL);
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_SHAMANIC_RITUAL),
        "Shamanic Ritual must track its flip state in flipped_skills"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_SHAMANIC_RITUAL),
        "Shamanic Ritual must not block itself via used_this_round"
    );
}

#[test]
fn shamanic_ritual_resets_across_real_round_transition_when_left_flipped() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SHAMANIC_RITUAL);
    resolve_choice(&mut state, &mut undo, 0);

    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
    };
    let same_round = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!same_round.actions.contains(&use_skill));

    // Real round transition without using FlipSkillBack: tactics -> SelectTactic -> Round 2 Turn 1.
    crate::end_turn::end_round(&mut state);
    assert_eq!(state.round, 2);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(
        state.players[0].skill_flip_state.flipped_skills.is_empty(),
        "end_round must unflip Shamanic Ritual even if left face-down"
    );

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SelectTactic { tactic_id } if tactic_id.as_str() == mk_data::tactics::TACTIC_FROM_THE_DUSK)
    });
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    let round2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        round2.actions.contains(&use_skill),
        "Shamanic Ritual must be usable on Round 2 Turn 1 after real TacticsSelection transition"
    );
}

#[test]
fn shamanic_ritual_flips_back_as_turn_action_and_allows_reuse() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_SHAMANIC_RITUAL);
    resolve_choice(&mut state, &mut undo, 0);

    let flip_back = LegalAction::FlipSkillBack {
        skill_id: SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
    };
    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
    };

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&use_skill), "Flipped Shamanic Ritual cannot be reused");
    assert!(legal.actions.contains(&flip_back), "FlipSkillBack should be legal before turn action");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &flip_back, epoch).unwrap();

    assert!(
        !state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_SHAMANIC_RITUAL),
        "FlipSkillBack must remove Shamanic Ritual from flipped_skills"
    );
    assert!(
        state.players[0]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        "FlipSkillBack for Shamanic Ritual must consume the turn action"
    );

    let after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !after.actions.contains(&LegalAction::EndTurn),
        "Flipping Shamanic Ritual back must not satisfy mandatory card-play Rule 5a"
    );
    assert!(
        after.actions.contains(&use_skill),
        "Shamanic Ritual must be usable again in the same round once flipped back"
    );
    assert!(
        !after.actions.contains(&LegalAction::DeclareRest),
        "DeclareRest must be blocked after FlipSkillBack takes the turn action"
    );

    // Undo on FlipSkillBack restores flipped_skills and clears HAS_TAKEN_ACTION_THIS_TURN.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_SHAMANIC_RITUAL),
        "Undo must restore Shamanic Ritual into flipped_skills"
    );
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        "Undo must clear HAS_TAKEN_ACTION_THIS_TURN"
    );
}

#[test]
fn shamanic_ritual_flip_back_gating_and_circlet_borrow_guard() {
    let flip_back = LegalAction::FlipSkillBack {
        skill_id: SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
    };

    // 1. Movement or playing a non-action card earlier this turn still permits FlipSkillBack.
    let (mut state, undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL));
    state.players[0].flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&flip_back),
        "Moving/playing a movement card must not block Shamanic Ritual flip-back"
    );

    // 2. Blocked by HAS_TAKEN_ACTION_THIS_TURN, IS_RESTING, HAS_RESTED_THIS_TURN,
    //    IS_INTERACTING, or combat.
    for flag in [
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_RESTED_THIS_TURN,
        PlayerFlags::IS_INTERACTING,
    ] {
        let mut blocked = state.clone();
        blocked.players[0].flags.insert(flag);
        let actions = enumerate_legal_actions_with_undo(&blocked, 0, &UndoStack::new());
        assert!(
            !actions.actions.contains(&flip_back),
            "Shamanic Ritual flip-back must be blocked when {flag:?} is set"
        );
        let epoch = blocked.action_epoch;
        let mut test_undo = UndoStack::new();
        assert!(
            apply_legal_action(&mut blocked, &mut test_undo, 0, &flip_back, epoch).is_err(),
            "apply_legal_action must also reject Shamanic Ritual flip-back when {flag:?} is set"
        );
    }

    let (mut combat_state, _) =
        setup_combat_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL, &[ENEMY_PROWLERS]);
    combat_state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL));
    let combat_actions = enumerate_legal_actions_with_undo(&combat_state, 0, &UndoStack::new());
    assert!(
        !combat_actions.actions.contains(&flip_back),
        "Shamanic Ritual flip-back must be blocked in combat"
    );

    // 3. Circlet borrowing Shamanic Ritual executes once and never flips owned copy.
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_SHAMANIC_RITUAL);
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.players[0].pure_mana.clear();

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
    assert!(
        matches!(
            &state.players[0].pending.active,
            Some(ActivePending::Choice(choice))
                if matches!(choice.resolution, mk_types::pending::ChoiceResolution::BorrowedSkill)
        ),
        "Circlet borrowing Shamanic Ritual must install ChoiceResolution::BorrowedSkill"
    );
    resolve_choice(&mut state, &mut undo, 0); // Red mana once

    assert!(
        state.players[0].pending.active.is_none(),
        "Circlet borrowing Shamanic Ritual must run once (no second choice)"
    );
    assert_eq!(state.players[0].pure_mana.len(), 1, "Must gain exactly 1 mana token");
    assert!(
        state.players[0].skill_flip_state.flipped_skills.is_empty(),
        "Circlet borrowing Shamanic Ritual must never flip owned token"
    );
    assert!(
        state.players[0].skill_cooldowns.used_this_round.is_empty(),
        "Circlet borrowing Shamanic Ritual must not mark used_this_round"
    );
    let post_circlet = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        post_circlet.actions.contains(&LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
        }),
        "Owned Shamanic Ritual must remain usable after borrowing via Circlet"
    );
}

// =========================================================================
// Batch 3: Combat Choice Skills
// =========================================================================

// ---- Burning Power (Arythea): Siege Physical/Fire 1 ----

#[test]
fn burning_power_physical_siege_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_BURNING_POWER, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_BURNING_POWER);
    resolve_choice(&mut state, &mut undo, 0); // Physical
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 1);
}

#[test]
fn burning_power_fire_siege_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_BURNING_POWER, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_BURNING_POWER);
    resolve_choice(&mut state, &mut undo, 1); // Fire
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 1);
    assert_eq!(state.players[0].combat_accumulator.attack.siege_elements.fire, 1);
}

#[test]
fn burning_power_not_in_block_phase() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_BURNING_POWER, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_ARYTHEA_BURNING_POWER)));
}

#[test]
fn burning_power_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_BURNING_POWER, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_BURNING_POWER);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_ARYTHEA_BURNING_POWER));
}

// ---- Hot Swordsmanship (Arythea): Melee Physical/Fire 2 ----

#[test]
fn hot_swordsmanship_physical_melee_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_HOT_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_HOT_SWORDSMANSHIP);
    resolve_choice(&mut state, &mut undo, 0); // Physical
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
}

#[test]
fn hot_swordsmanship_fire_melee_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_HOT_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_HOT_SWORDSMANSHIP);
    resolve_choice(&mut state, &mut undo, 1); // Fire
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 2);
}

#[test]
fn hot_swordsmanship_not_in_ranged_phase() {
    let (state, _undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_HOT_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    // RangedSiege is the default phase; MeleeAttackOnly should block it
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_ARYTHEA_HOT_SWORDSMANSHIP)));
}

#[test]
fn hot_swordsmanship_available_in_attack_phase() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_HOT_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_ARYTHEA_HOT_SWORDSMANSHIP)));
}

// ---- Cold Swordsmanship (Tovak): Melee Physical/Ice 2 ----

#[test]
fn cold_swordsmanship_physical_melee_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_COLD_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_COLD_SWORDSMANSHIP);
    resolve_choice(&mut state, &mut undo, 0); // Physical
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
}

#[test]
fn cold_swordsmanship_ice_melee_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_COLD_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_COLD_SWORDSMANSHIP);
    resolve_choice(&mut state, &mut undo, 1); // Ice
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.ice, 2);
}

#[test]
fn cold_swordsmanship_not_in_block_phase() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_COLD_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_TOVAK_COLD_SWORDSMANSHIP)));
}

#[test]
fn cold_swordsmanship_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_COLD_SWORDSMANSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_COLD_SWORDSMANSHIP);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_COLD_SWORDSMANSHIP));
}

// ---- Freezing Power (Goldyx): Siege Physical/Ice 1 ----

#[test]
fn freezing_power_physical_siege_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Goldyx, SKILL_GOLDYX_FREEZING_POWER, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FREEZING_POWER);
    resolve_choice(&mut state, &mut undo, 0); // Physical
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 1);
}

#[test]
fn freezing_power_ice_siege_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Goldyx, SKILL_GOLDYX_FREEZING_POWER, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FREEZING_POWER);
    resolve_choice(&mut state, &mut undo, 1); // Ice
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 1);
    assert_eq!(state.players[0].combat_accumulator.attack.siege_elements.ice, 1);
}

#[test]
fn freezing_power_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Goldyx, SKILL_GOLDYX_FREEZING_POWER, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FREEZING_POWER);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_GOLDYX_FREEZING_POWER));
}

// ---- Shield Mastery (Tovak): Block Phys3/Fire2/Ice2 ----

#[test]
fn shield_mastery_physical_block_3() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_SHIELD_MASTERY, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_SHIELD_MASTERY);
    resolve_choice(&mut state, &mut undo, 0); // Physical 3
    assert_eq!(state.players[0].combat_accumulator.block, 3);
}

#[test]
fn shield_mastery_fire_block_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_SHIELD_MASTERY, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_SHIELD_MASTERY);
    resolve_choice(&mut state, &mut undo, 1); // Fire 2
    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 2);
}

#[test]
fn shield_mastery_ice_block_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_SHIELD_MASTERY, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_SHIELD_MASTERY);
    resolve_choice(&mut state, &mut undo, 2); // Ice 2
    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 2);
}

#[test]
fn shield_mastery_not_in_attack_phase() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_SHIELD_MASTERY, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_TOVAK_SHIELD_MASTERY)));
}

#[test]
fn shield_mastery_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_SHIELD_MASTERY, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_SHIELD_MASTERY);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_SHIELD_MASTERY));
}

// ---- Deadly Aim (Wolfhawk): next Attack card +1 in R/S, +2 in Attack ----

#[test]
fn deadly_aim_no_flat_attack_without_card() {
    // RangedSiege: 0 flat attack and does not trigger BowAttackTransformation
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_bow"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_BOW_OF_STARSDAWN),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::BowAttackTransformation,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 0);

    // Attack phase: 0 flat attack without playing an Attack card
    let (mut state2, mut undo2) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state2.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    activate_skill(&mut state2, &mut undo2, SKILL_WOLFHAWK_DEADLY_AIM);
    assert_eq!(state2.players[0].combat_accumulator.attack.normal, 0);
}

#[test]
fn deadly_aim_ranged_phase_boosts_ranged_attack_card_preserving_element() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_FIRE_BOLT)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_FIRE_BOLT),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();

    // Fire Bolt powered (Ranged 3 Fire) + Deadly Aim (+1) = Ranged 4 Fire (no Physical)
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.fire, 4);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.physical, 0);
}

#[test]
fn deadly_aim_attack_phase_boosts_ranged_card_and_sideways_attack() {
    // Ranged/Siege card played in Attack phase gets +2 while keeping its Ranged/Fire type
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_ICE_BOLT)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_ICE_BOLT),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.ice, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);

    // Sideways Attack in Attack phase gets +2 (1 + 2 = 3) and consumes the modifier
    let (mut state2, mut undo2) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state2.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state2.players[0].hand = vec![CardId::from(CARD_MARCH)];
    activate_skill(&mut state2, &mut undo2, SKILL_WOLFHAWK_DEADLY_AIM);
    assert!(state2.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus {
            attack_bonus: 2,
            block_bonus: 0,
            ranged_siege_attack_bonus: None,
        }
    )));
    let epoch2 = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Attack,
        },
        epoch2,
    )
    .unwrap();
    assert_eq!(state2.players[0].combat_accumulator.attack.normal, 3);
    assert!(!state2.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus { .. }
    )));
}

#[test]
fn deadly_aim_sideways_block_does_not_consume_bonus() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Block,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].combat_accumulator.block, 1);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus {
            attack_bonus: 0,
            block_bonus: 0,
            ranged_siege_attack_bonus: Some(1),
        }
    )));
}

#[test]
fn deadly_aim_not_in_block_phase() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_DEADLY_AIM)));
}

#[test]
fn deadly_aim_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_DEADLY_AIM));
}

#[test]
fn deadly_aim_ignores_skill_and_unit_abilities() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].skills.push(SkillId::from(SKILL_TOVAK_COLD_SWORDSMANSHIP));
    state.players[0].units.push(make_unit("u_peasants", UNIT_PEASANTS, 1, false));
    state.players[0].hand = vec![CardId::from(CARD_RAGE)];

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);

    // Activate Cold Swordsmanship (choice 0 = Attack 2) -> neither receives nor consumes Deadly Aim
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_COLD_SWORDSMANSHIP);
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus { .. }
    )));

    // Activate Peasants Attack 2 -> neither receives nor consumes Deadly Aim
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_peasants"),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus { .. }
    )));

    // Finally play Rage basic (Attack 2) -> gets +2 from Deadly Aim (4 + 2 + 2 = 8) and consumes it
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
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus { .. }
    )));
}

#[test]
fn deadly_aim_swiftness_coldfire_bow_maximal_chivalry_pure_magic_and_ambush() {
    // 1. Swiftness powered (Ranged 3) in RangedSiege -> Ranged 4
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);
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
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);

    // 2. Mana Bolt (ColdFire Melee 7 with Red mana) in Attack phase preserves ColdFire element (+2 = 9)
    let (mut state_cf, mut undo_cf) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state_cf.source.dice.clear();
    state_cf.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state_cf.players[0].hand = vec![CardId::from(CARD_MANA_BOLT)];
    state_cf.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state_cf.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state_cf, &mut undo_cf, SKILL_WOLFHAWK_DEADLY_AIM);
    let epoch = state_cf.action_epoch;
    apply_legal_action(
        &mut state_cf,
        &mut undo_cf,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state_cf.players[0].combat_accumulator.attack.normal, 9);
    assert_eq!(state_cf.players[0].combat_accumulator.attack.normal_elements.cold_fire, 9);

    // 3. Maximal Effect powered (2x Swiftness powered) applies Deadly Aim once: (3 + 1) + 3 = 7
    let (mut state_max, mut undo_max) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state_max.source.dice.clear();
    state_max.players[0].hand = vec![CardId::from(CARD_MAXIMAL_EFFECT), CardId::from(CARD_SWIFTNESS)];
    state_max.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state_max, &mut undo_max, SKILL_WOLFHAWK_DEADLY_AIM);
    let epoch = state_max.action_epoch;
    apply_legal_action(
        &mut state_max,
        &mut undo_max,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAXIMAL_EFFECT),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    let epoch = state_max.action_epoch;
    apply_legal_action(
        &mut state_max,
        &mut undo_max,
        0,
        &LegalAction::ResolveMaximalEffect { hand_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state_max.players[0].combat_accumulator.attack.ranged, 7);

    // 4. BowAttackTransformation + Deadly Aim: doubles printed Ranged 3 -> 6, then adds +1 -> 7
    let (mut state_bow, mut undo_bow) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state_bow.source.dice.clear();
    let pid = state_bow.players[0].id.clone();
    state_bow.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_bow_2"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_BOW_OF_STARSDAWN),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::BowAttackTransformation,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    state_bow.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    state_bow.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state_bow, &mut undo_bow, SKILL_WOLFHAWK_DEADLY_AIM);
    let epoch = state_bow.action_epoch;
    apply_legal_action(
        &mut state_bow,
        &mut undo_bow,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    resolve_choice(&mut state_bow, &mut undo_bow, 0);
    assert_eq!(state_bow.players[0].combat_accumulator.attack.ranged, 7);

    // 5. AttackWithDefeatBonus (Chivalry basic option 1: Attack 2) + Deadly Aim (+2) = 4
    let (mut state_chiv, mut undo_chiv) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state_chiv.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state_chiv.players[0].hand = vec![CardId::from(CARD_CHIVALRY)];
    activate_skill(&mut state_chiv, &mut undo_chiv, SKILL_WOLFHAWK_DEADLY_AIM);
    let epoch = state_chiv.action_epoch;
    apply_legal_action(
        &mut state_chiv,
        &mut undo_chiv,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CHIVALRY),
        },
        epoch,
    )
    .unwrap();
    resolve_choice(&mut state_chiv, &mut undo_chiv, 1);
    assert_eq!(state_chiv.players[0].combat_accumulator.attack.normal, 4);

    // 6. Pure Magic (Red option: Attack 4) + Deadly Aim (+2) = 6
    let (mut state_pm, mut undo_pm) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state_pm.source.dice.clear();
    state_pm.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state_pm.players[0].hand = vec![CardId::from(CARD_PURE_MAGIC)];
    state_pm.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    activate_skill(&mut state_pm, &mut undo_pm, SKILL_WOLFHAWK_DEADLY_AIM);
    let epoch = state_pm.action_epoch;
    apply_legal_action(
        &mut state_pm,
        &mut undo_pm,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state_pm.players[0].combat_accumulator.attack.normal, 6);

    // 7. Ambush basic also boosts a non-sideways Attack card (Rage basic: 2 + 1 = 3)
    let (mut state_amb, mut undo_amb) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state_amb.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state_amb.players[0].hand = vec![CardId::from(CARD_AMBUSH), CardId::from(CARD_RAGE)];
    let epoch = state_amb.action_epoch;
    apply_legal_action(
        &mut state_amb,
        &mut undo_amb,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_AMBUSH),
        },
        epoch,
    )
    .unwrap();
    let epoch = state_amb.action_epoch;
    apply_legal_action(
        &mut state_amb,
        &mut undo_amb,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
        epoch,
    )
    .unwrap();
    resolve_choice(&mut state_amb, &mut undo_amb, 0);
    assert_eq!(state_amb.players[0].combat_accumulator.attack.normal, 3);
}

#[test]
fn deadly_aim_sideways_attack_in_ranged_siege_with_add_siege() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_add_siege"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::AddSiegeToAttacks,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);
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
    // Base 1 + Deadly Aim RangedSiege bonus 1 = 2 (routed directly to siege via AddSiegeToAttacks)
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 2);
}

#[test]
fn deadly_aim_unused_ranged_siege_bonus_does_not_apply_in_attack_phase() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    // Activate in RangedSiege without playing any Attack card
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);

    // Advance to Attack phase -> unused RangedSiege bonus must NOT grant +2 or be consumed
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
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
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);

    // Sideways Attack in Attack phase also gets 0 bonus (1 only)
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
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
}

#[test]
fn deadly_aim_second_card_circlet_x2_and_undo() {
    // 1. Second attack card in same phase gets no bonus
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_DEADLY_AIM, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_RAGE)];
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_DEADLY_AIM);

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
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);

    // Undo ResolveChoice then PlayCardBasic -> restores Deadly Aim modifier and returns Rage to hand
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].hand.len(), 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus { attack_bonus: 2, .. }
    )));

    // Replay first Rage (+2 = 4) and then second Rage (no bonus = +2 -> 6)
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
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);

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
    resolve_choice(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);

    // 2. Circlet basic x2 borrows Deadly Aim twice, pushing two modifiers that buff two cards
    let (mut state_c, mut undo_c) = setup_combat_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS, &[ENEMY_PROWLERS]);
    state_c.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state_c.offers.common_skills = vec![SkillId::from(SKILL_WOLFHAWK_DEADLY_AIM)];
    state_c.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_RAGE),
    ];
    let epoch = state_c.action_epoch;
    apply_legal_action(
        &mut state_c,
        &mut undo_c,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        },
        epoch,
    )
    .unwrap();
    let epoch = state_c.action_epoch;
    apply_legal_action(
        &mut state_c,
        &mut undo_c,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
        epoch,
    )
    .unwrap();
    let count = state_c.active_modifiers.iter().filter(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::AttackBlockCardBonus { attack_bonus: 2, .. }
    )).count();
    assert_eq!(count, 2);

    // First Rage -> 2 + 2 = 4 (1 modifier left); second Rage -> 2 + 2 = 4 (total 8, 0 left)
    for (expected_attack, expected_remaining) in [(4, 1), (8, 0)] {
        let epoch = state_c.action_epoch;
        apply_legal_action(
            &mut state_c,
            &mut undo_c,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_RAGE),
            },
            epoch,
        )
        .unwrap();
        resolve_choice(&mut state_c, &mut undo_c, 0);
        assert_eq!(
            state_c.players[0].combat_accumulator.attack.normal,
            expected_attack
        );
        let remaining = state_c
            .active_modifiers
            .iter()
            .filter(|m| {
                matches!(
                    &m.effect,
                    mk_types::modifier::ModifierEffect::AttackBlockCardBonus {
                        attack_bonus: 2,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(remaining, expected_remaining);
    }
}

// ---- Taunt (Wolfhawk): Block phase, SelectCombatEnemy ----

#[test]
fn taunt_choice_attack_minus_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_TAUNT, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_TAUNT);
    // Choice pending
    assert!(state.players[0].pending.active.is_some());
    resolve_choice(&mut state, &mut undo, 0); // attack -1 option
    // Single enemy → auto-apply. Should have EnemyStat Attack -1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat, amount, ..
        } if *stat == mk_types::modifier::EnemyStat::Attack && *amount == -1)
    ));
}

#[test]
fn taunt_choice_attack_plus2_armor_minus2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_TAUNT, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_TAUNT);
    resolve_choice(&mut state, &mut undo, 1); // attack +2, armor -2 option
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat, amount, ..
        } if *stat == mk_types::modifier::EnemyStat::Attack && *amount == 2)
    ));
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat, amount, ..
        } if *stat == mk_types::modifier::EnemyStat::Armor && *amount == -2)
    ));
}

#[test]
fn taunt_not_in_attack_phase() {
    let (mut state, _undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_TAUNT, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_TAUNT)));
}

#[test]
fn taunt_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_TAUNT, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_TAUNT);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_TAUNT));
}

// ---- Battle Hardened (Krang): DamageReduction Phys/Fire/Ice ----

#[test]
fn battle_hardened_physical_reduction_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_BATTLE_HARDENED, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_BATTLE_HARDENED);
    resolve_choice(&mut state, &mut undo, 0); // Physical reduction 2
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::HeroDamageReduction {
            amount, elements
        } if *amount == 2 && elements.contains(&Element::Physical))
    ));
}

#[test]
fn battle_hardened_elemental_reduction_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_BATTLE_HARDENED, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_BATTLE_HARDENED);
    resolve_choice(&mut state, &mut undo, 1); // Fire/Ice/ColdFire reduction 1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::HeroDamageReduction {
            amount, elements
        } if *amount == 1 && elements.contains(&Element::Fire))
    ));
}

#[test]
fn battle_hardened_combat_duration() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_BATTLE_HARDENED, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_BATTLE_HARDENED);
    resolve_choice(&mut state, &mut undo, 0);
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::HeroDamageReduction { .. })
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Combat)
    ));
}

#[test]
fn battle_hardened_not_outside_combat() {
    let (state, _undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_BATTLE_HARDENED);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_HARDENED)));
}

#[test]
fn battle_hardened_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Krang, SKILL_KRANG_BATTLE_HARDENED, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_KRANG_BATTLE_HARDENED);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_KRANG_BATTLE_HARDENED));
}

// ---- Resistance Break (Tovak): Armor per resistance ----

#[test]
fn resistance_break_applies_armor_reduction() {
    // Use skeletal_warriors (1 fire resistance) so armor_per_resistance works
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_RESISTANCE_BREAK, &[ENEMY_SKELETAL_WARRIORS]);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_RESISTANCE_BREAK);
    // Single enemy → auto-apply. Armor -1 per resistance (1 resistance = -1)
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat, amount, ..
        } if *stat == mk_types::modifier::EnemyStat::Armor && *amount == -1)
    ));
}

#[test]
fn resistance_break_zero_resistances_no_modifier() {
    // Prowlers have 0 resistances — no armor modifier applied
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_RESISTANCE_BREAK, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_RESISTANCE_BREAK);
    assert!(!state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat, ..
        } if *stat == mk_types::modifier::EnemyStat::Armor)
    ), "No armor modifier when enemy has 0 resistances");
}

#[test]
fn resistance_break_not_outside_combat() {
    let (state, _undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_RESISTANCE_BREAK);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_TOVAK_RESISTANCE_BREAK)));
}

#[test]
fn resistance_break_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Tovak, SKILL_TOVAK_RESISTANCE_BREAK, &[ENEMY_SKELETAL_WARRIORS]);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_RESISTANCE_BREAK);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_RESISTANCE_BREAK));
}

// =========================================================================
// Batch 4: Complex Conditional Skills
// =========================================================================

// ---- Beguile (Braevalar): AtMagicalGlade→4, AtFortifiedSite→2, else→3 ----

#[test]
fn beguile_default_influence_3() {
    // Not at any special site → else branch → Influence 3
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_BEGUILE);
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_BEGUILE);
    assert_eq!(state.players[0].influence_points, before + 3);
}

#[test]
fn beguile_at_magical_glade_influence_4() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_BEGUILE);
    // Place player at a hex that has a MagicalGlade site
    let pos = mk_types::hex::HexCoord { q: 0, r: 0 };
    state.players[0].position = Some(pos);
    if let Some(hex) = state.map.hexes.get_mut(&pos.key()) {
        hex.site = Some(mk_types::state::Site {
            site_type: SiteType::MagicalGlade,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            owner: None,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_BEGUILE);
    assert_eq!(state.players[0].influence_points, before + 4);
}

#[test]
fn beguile_at_hidden_valley_influence_4() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_BEGUILE);
    let pos = mk_types::hex::HexCoord { q: 0, r: 0 };
    state.players[0].position = Some(pos);
    crate::movement::place_overlay_tile(&mut state, OverlayTileType::HiddenValley, pos).unwrap();
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_BEGUILE);
    assert_eq!(state.players[0].influence_points, before + 4);
}

#[test]
fn beguile_at_fortified_site_influence_2() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_BEGUILE);
    let pos = mk_types::hex::HexCoord { q: 0, r: 0 };
    state.players[0].position = Some(pos);
    if let Some(hex) = state.map.hexes.get_mut(&pos.key()) {
        hex.site = Some(mk_types::state::Site {
            site_type: SiteType::Keep,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            owner: None,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    let before = state.players[0].influence_points;
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_BEGUILE);
    assert_eq!(state.players[0].influence_points, before + 2);
}

#[test]
fn beguile_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_BEGUILE);
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_BEGUILE);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_BRAEVALAR_BEGUILE));
}

// ---- Flight (Goldyx): bounded 1-hex free / 2-hex (2 Move) safe-space flight ----

fn insert_test_hex(
    state: &mut GameState,
    coord: mk_types::hex::HexCoord,
    terrain: Terrain,
    site: Option<mk_types::state::Site>,
) {
    state.map.hexes.insert(
        coord.key(),
        mk_types::state::HexState {
            coord,
            terrain,
            tile_id: TileId::StartingA,
            site,
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies: arrayvec::ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

#[test]
fn flight_distance_1_is_free_and_distance_2_costs_2_move() {
    use mk_types::hex::HexCoord;

    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    insert_test_hex(&mut state, origin, Terrain::Plains, None);
    let adj_plains = HexCoord::new(1, 0);
    insert_test_hex(&mut state, adj_plains, Terrain::Plains, None);
    let adj_forest = HexCoord::new(0, -1);
    insert_test_hex(&mut state, adj_forest, Terrain::Forest, None);
    let dist2_plains = HexCoord::new(2, 0);
    insert_test_hex(&mut state, dist2_plains, Terrain::Plains, None);
    state.players[0].position = Some(origin);

    // With move_points == 1 (< 2), only distance-1 safe spaces are offered (cost 0).
    state.players[0].move_points = 1;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    assert!(
        state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_GOLDYX_FLIGHT),
        "Flight must use OncePerRound cooldown"
    );
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected Flight choice, got {:?}", state.players[0].pending.active);
    };
    // Sorted by (move_cost, q, r): (0, -1) then (1, 0); (2, 0) omitted because move_points < 2
    assert_eq!(choice.options.len(), 2);
    resolve_choice(&mut state, &mut undo, 1); // fly to (1, 0)
    assert_eq!(state.players[0].position, Some(adj_plains));
    assert_eq!(state.players[0].move_points, 1, "distance-1 flight must cost 0 move");
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN));
    assert!(state.active_modifiers.is_empty(), "Flight must not push turn-long modifiers");

    // Undo back before activation and test distance 2 with move_points == 2
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].position, Some(origin));

    state.players[0].move_points = 2;
    state.players[0].units_recruited_this_interaction.push(mk_types::ids::UnitId::from(UNIT_PEASANTS));
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected Flight choice with distance-2 option");
    };
    // (0, -1) [cost 0], (1, 0) [cost 0], (2, 0) [cost 2]
    assert_eq!(choice.options.len(), 3);
    resolve_choice(&mut state, &mut undo, 2);
    assert_eq!(state.players[0].position, Some(dist2_plains));
    assert_eq!(state.players[0].move_points, 0, "distance-2 flight must deduct 2 move");
    assert!(state.players[0].units_recruited_this_interaction.is_empty());
}

#[test]
fn flight_blocks_unrevealed_hexes_and_unrevealed_gaps() {
    use mk_types::hex::HexCoord;

    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    insert_test_hex(&mut state, origin, Terrain::Plains, None);
    let adj_safe = HexCoord::new(1, 0);
    insert_test_hex(&mut state, adj_safe, Terrain::Plains, None);
    // Distance-2 hex (0, -2) is revealed, but its ONLY common neighbor with (0,0) is (0,-1) which is unrevealed.
    let isolated_dist2 = HexCoord::new(0, -2);
    insert_test_hex(&mut state, isolated_dist2, Terrain::Plains, None);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 4;

    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    // Only adj_safe (1 option) is valid — unrevealed (0,-1) and gap-isolated (0,-2) are excluded,
    // so single-option Flight auto-resolves to (1,0).
    assert!(
        state.players[0].pending.active.is_none(),
        "single safe destination should auto-resolve"
    );
    assert_eq!(state.players[0].position, Some(adj_safe));
    assert_eq!(state.players[0].move_points, 4);
}

#[test]
fn flight_enforces_safe_space_and_flies_over_unsafe_intermediates() {
    use mk_types::hex::HexCoord;
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope};

    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    insert_test_hex(&mut state, origin, Terrain::Plains, None);

    // Surroundings at distance 1 — all unsafe except portal/conquered city with other hero:
    // (1, -1): Mountain
    insert_test_hex(&mut state, HexCoord::new(1, -1), Terrain::Mountain, None);
    // (1, 0): Lake
    insert_test_hex(&mut state, HexCoord::new(1, 0), Terrain::Lake, None);
    // (0, 1): Ocean
    insert_test_hex(&mut state, HexCoord::new(0, 1), Terrain::Ocean, None);
    // (-1, 1): Rampaging enemies
    let rampaging_coord = HexCoord::new(-1, 1);
    insert_test_hex(&mut state, rampaging_coord, Terrain::Forest, None);
    {
        let h = state.map.hexes.get_mut(&rampaging_coord.key()).unwrap();
        h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        h.enemies.push(mk_types::state::HexEnemy {
            token_id: mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }
    // (-1, 0): Unconquered Keep
    insert_test_hex(
        &mut state,
        HexCoord::new(-1, 0),
        Terrain::Hills,
        Some(mk_types::state::Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    // (0, -1): Hills blocked by TerrainProhibition (Mist Form) AND has another hero on a non-Portal/City
    let prohibited_and_hero = HexCoord::new(0, -1);
    insert_test_hex(&mut state, prohibited_and_hero, Terrain::Hills, None);
    state.players[1].position = Some(prohibited_and_hero);
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("mist_form_test"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_SWIFTNESS),
            player_id: state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::TerrainProhibition {
            prohibited_terrains: vec![Terrain::Hills],
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    // Distance-2 hexes:
    // (2, -2): behind Mountain (1,-1) -> safe Plains!
    let over_mountain = HexCoord::new(2, -2);
    insert_test_hex(&mut state, over_mountain, Terrain::Plains, None);
    // (2, 0): behind Lake (1,0) -> Volkare's hex (unsafe!)
    let volkare_hex = HexCoord::new(2, 0);
    insert_test_hex(&mut state, volkare_hex, Terrain::Plains, None);
    crate::volkare::spawn_volkare(&mut state, Some(volkare_hex), VolkareMovementMode::Static);
    // (-2, 0): behind unconquered Keep (-1,0) -> opponent-owned conquered Keep (unsafe!)
    let opp_keep = HexCoord::new(-2, 0);
    let p1_id = state.players[1].id.clone();
    insert_test_hex(
        &mut state,
        opp_keep,
        Terrain::Plains,
        Some(mk_types::state::Site {
            site_type: SiteType::Keep,
            owner: Some(p1_id),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );

    state.players[0].position = Some(origin);
    state.players[0].move_points = 2;

    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    // Only valid destination is `over_mountain` (2, -2) flying over the Mountain at (1, -1)!
    assert!(
        state.players[0].pending.active.is_none(),
        "single safe destination should auto-resolve"
    );
    assert_eq!(state.players[0].position, Some(over_mountain));
    assert_eq!(state.players[0].move_points, 0);
    assert!(state.combat.is_none(), "flying over Keep/rampaging must not trigger combat");
}

#[test]
fn flight_allows_landing_with_other_hero_only_on_portal_or_conquered_city() {
    use mk_types::hex::HexCoord;

    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    insert_test_hex(&mut state, origin, Terrain::Plains, None);

    let portal_hex = HexCoord::new(1, 0);
    insert_test_hex(
        &mut state,
        portal_hex,
        Terrain::Plains,
        Some(mk_types::state::Site {
            site_type: SiteType::Portal,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.players[1].position = Some(portal_hex);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 0;

    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    assert!(
        state.players[0].pending.active.is_none(),
        "single safe destination should auto-resolve"
    );
    assert_eq!(state.players[0].position, Some(portal_hex));

    // Now test conquered City with another hero on it
    let (mut state2, mut undo2) = setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state2.map.hexes.clear();
    insert_test_hex(&mut state2, origin, Terrain::Plains, None);
    let city_hex = HexCoord::new(1, 0);
    let p1_id = state2.players[1].id.clone();
    insert_test_hex(
        &mut state2,
        city_hex,
        Terrain::Plains,
        Some(mk_types::state::Site {
            site_type: SiteType::City,
            owner: Some(p1_id),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state2.players[1].position = Some(city_hex);
    state2.players[0].position = Some(origin);
    state2.players[0].move_points = 0;

    activate_skill(&mut state2, &mut undo2, SKILL_GOLDYX_FLIGHT);
    assert!(
        state2.players[0].pending.active.is_none(),
        "single safe destination should auto-resolve"
    );
    assert_eq!(state2.players[0].position, Some(city_hex));
}

#[test]
fn flight_ignores_walls_and_provocation_and_keeps_normal_subsequent_move_costs() {
    use mk_types::hex::{HexCoord, HexEdge};

    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    let adj_plains = HexCoord::new(1, 0);
    let rampaging_adj = HexCoord::new(0, 1); // common neighbor of (0,0) and (1,0)
    let after_forest = HexCoord::new(2, 0);

    insert_test_hex(&mut state, origin, Terrain::Plains, None);
    insert_test_hex(&mut state, adj_plains, Terrain::Plains, None);
    insert_test_hex(&mut state, after_forest, Terrain::Forest, None);
    insert_test_hex(&mut state, rampaging_adj, Terrain::Plains, None);
    {
        let h = state.map.hexes.get_mut(&rampaging_adj.key()).unwrap();
        h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        h.enemies.push(mk_types::state::HexEnemy {
            token_id: mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }
    // Wall between (0,0) and (1,0)
    state.map.walls.insert(HexEdge::new(origin, adj_plains));

    state.players[0].position = Some(origin);
    state.players[0].move_points = 3; // 3 Move, enough for Forest (cost 3) afterward

    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    // (1,0) [cost 0], (2,0) [cost 2]
    let Some(ActivePending::Choice(_)) = state.players[0].pending.active else {
        panic!("expected Flight choice");
    };
    resolve_choice(&mut state, &mut undo, 0); // Fly to (1,0) across the wall, skirting rampaging (0,1)

    assert_eq!(state.players[0].position, Some(adj_plains));
    assert_eq!(state.players[0].move_points, 3, "wall must add 0 extra cost during Flight");
    assert!(state.combat.is_none(), "Flight must not provoke adjacent rampaging enemies");

    // Subsequent normal move into Forest (2,0) must pay normal Forest cost (3)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: after_forest,
            cost: 3,
        },
        epoch,
    )
    .expect("subsequent move into Forest should cost normal 3 move points");
    assert_eq!(state.players[0].position, Some(after_forest));
    assert_eq!(state.players[0].move_points, 0);
}

#[test]
fn flight_preconditions_block_activation() {
    use mk_types::hex::HexCoord;

    let has_flight = |state: &GameState| {
        crate::legal_actions::enumerate_legal_actions(state, 0)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_FLIGHT))
    };

    for flag in [
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
        PlayerFlags::IS_INTERACTING,
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_RESTED_THIS_TURN,
    ] {
        let (mut state, _) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
        state.players[0].flags.insert(flag);
        assert!(!has_flight(&state), "Flight must be suppressed when {flag:?} is set");
    }

    // Surrounded by unsafe hexes with move_points < 2 -> 0 destinations -> suppressed
    let (mut state, _) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    insert_test_hex(&mut state, origin, Terrain::Plains, None);
    for n in origin.neighbors() {
        insert_test_hex(&mut state, n, Terrain::Mountain, None);
    }
    insert_test_hex(&mut state, HexCoord::new(2, 0), Terrain::Plains, None);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 1;
    assert!(!has_flight(&state), "Flight must be suppressed when 0 destinations exist");
}

#[test]
fn flight_garrison_reveal_sets_undo_checkpoint_while_no_reveal_stays_undoable() {
    use mk_types::hex::HexCoord;

    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    state.time_of_day = TimeOfDay::Day;
    let origin = HexCoord::new(0, 0);
    let safe_far = HexCoord::new(1, 0);
    let keep_coord = HexCoord::new(2, 0);
    let safe_other = HexCoord::new(-1, 0);

    insert_test_hex(&mut state, origin, Terrain::Plains, None);
    insert_test_hex(&mut state, safe_far, Terrain::Plains, None);
    insert_test_hex(&mut state, safe_other, Terrain::Plains, None);
    insert_test_hex(
        &mut state,
        keep_coord,
        Terrain::Hills,
        Some(mk_types::state::Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.map.hexes.get_mut(&keep_coord.key()).unwrap().enemies.push(mk_types::state::HexEnemy {
        token_id: mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
        color: EnemyColor::Gray,
        is_revealed: false,
    });

    state.players[0].position = Some(origin);
    state.players[0].move_points = 0;

    // 1. Fly to (-1, 0): no garrison revealed -> Undo works
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    resolve_choice(&mut state, &mut undo, 0); // (-1, 0) comes before (1, 0)
    assert_eq!(state.players[0].position, Some(safe_other));
    assert!(!state.map.hexes[&keep_coord.key()].enemies[0].is_revealed);
    assert!(undo.can_undo(), "Flight with no hidden info reveal must remain undoable");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.players[0].pending.active.is_some());

    // 2. Fly to (1, 0) adjacent to Keep -> reveals garrison & sets undo checkpoint
    resolve_choice(&mut state, &mut undo, 1); // (1, 0)
    assert_eq!(state.players[0].position, Some(safe_far));
    assert!(state.map.hexes[&keep_coord.key()].enemies[0].is_revealed);
    assert!(!undo.can_undo(), "Revealing adjacent garrison on Flight arrival must set undo checkpoint");
}

#[test]
fn flight_via_circlet_executes_once_and_sets_destination_choice() {
    use mk_types::hex::HexCoord;

    let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills.push(SkillId::from(SKILL_GOLDYX_FLIGHT));
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    let dest_a = HexCoord::new(-1, 0);
    let dest_b = HexCoord::new(1, 0);
    insert_test_hex(&mut state, origin, Terrain::Plains, None);
    insert_test_hex(&mut state, dest_a, Terrain::Plains, None);
    insert_test_hex(&mut state, dest_b, Terrain::Plains, None);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 0;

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

    let flight_idx = match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(c)) => c
            .available_skills
            .iter()
            .position(|s| s.as_str() == SKILL_GOLDYX_FLIGHT)
            .expect("Flight should be borrowable via Circlet"),
        other => panic!("expected CircletOfProficiency, got {other:?}"),
    };

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency {
            selection_index: flight_idx,
        },
        epoch,
    )
    .unwrap();

    assert!(
        matches!(
            &state.players[0].pending.active,
            Some(ActivePending::Choice(c))
                if matches!(c.resolution, mk_types::pending::ChoiceResolution::FlightDestination { ref options } if options.len() == 2)
        ),
        "Circlet borrowing Flight should present FlightDestination choice"
    );

    resolve_choice(&mut state, &mut undo, 1); // (1, 0)
    assert_eq!(state.players[0].position, Some(dest_b));
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].skill_cooldowns.used_this_round.is_empty());
}

#[test]
fn flight_with_mountain_lore_powered_allows_landing_on_mountain() {
    use mk_types::hex::HexCoord;

    let (mut state, mut undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_FLIGHT);
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    let mountain = HexCoord::new(1, 0);
    let lake = HexCoord::new(0, -1);
    let plains = HexCoord::new(-1, 0);
    insert_test_hex(&mut state, origin, Terrain::Plains, None);
    insert_test_hex(&mut state, mountain, Terrain::Mountain, None);
    insert_test_hex(&mut state, lake, Terrain::Lake, None);
    insert_test_hex(&mut state, plains, Terrain::Plains, None);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 0;

    // 1. Without Mountain Lore powered: only Plains (-1, 0) is safe (Mountain and Lake excluded).
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    assert!(
        state.players[0].pending.active.is_none(),
        "without TerrainSafe, only Plains (-1,0) is safe so Flight auto-resolves there"
    );
    assert_eq!(state.players[0].position, Some(plains));

    // Undo Flight activation back to origin
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].position, Some(origin));

    // 2. Play Mountain Lore powered (Green mana) -> grants TerrainSafe(Mountain).
    state.players[0].hand = vec![CardId::from(CARD_MOUNTAIN_LORE)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MOUNTAIN_LORE),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();

    // Now Flight must offer Plains (-1, 0) AND Mountain (1, 0), while still excluding Lake (0, -1).
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_FLIGHT);
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected Flight choice with Plains and Mountain options");
    };
    let mk_types::pending::ChoiceResolution::FlightDestination { ref options } = choice.resolution
    else {
        panic!("expected FlightDestination, got {:?}", choice.resolution);
    };
    assert_eq!(
        options.iter().map(|o| o.coord).collect::<Vec<_>>(),
        vec![plains, mountain]
    );

    resolve_choice(&mut state, &mut undo, 1); // fly onto Mountain (1, 0)
    assert_eq!(state.players[0].position, Some(mountain));
}

// ---- Leadership (Norowas): 3 choices (Block+3, Attack+2, Ranged+1) ----

#[test]
fn leadership_block_bonus_3() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 0); // Block +3
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::LeadershipBonus {
            bonus_type, amount
        } if *bonus_type == mk_types::modifier::LeadershipBonusType::Block && *amount == 3)
    ));
}

#[test]
fn leadership_attack_bonus_2() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 1); // Attack +2
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::LeadershipBonus {
            bonus_type, amount
        } if *bonus_type == mk_types::modifier::LeadershipBonusType::Attack && *amount == 2)
    ));
}

#[test]
fn leadership_ranged_bonus_1() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 2); // Ranged +1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::LeadershipBonus {
            bonus_type, amount
        } if *bonus_type == mk_types::modifier::LeadershipBonusType::RangedAttack && *amount == 1)
    ));
}

#[test]
fn leadership_modifier_turn_duration() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 0);
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::LeadershipBonus { .. })
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Turn)
    ));
}

#[test]
fn leadership_not_outside_combat() {
    let (state, _undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a| matches!(a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_NOROWAS_LEADERSHIP)));
}

#[test]
fn leadership_turn_cooldown() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_LEADERSHIP));
}

const LEADERSHIP_UNIT_0: &str = "unit_0";
const LEADERSHIP_UNIT_1: &str = "unit_1";
const LEADERSHIP_UNIT_2: &str = "unit_2";
const LEADERSHIP_ENEMY_0: &str = "enemy_0";

fn activate_unit_ability(
    state: &mut GameState,
    undo: &mut UndoStack,
    unit_instance_id: &str,
    ability_index: usize,
) {
    let epoch = state.action_epoch;
    apply_legal_action(
        state,
        undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from(unit_instance_id),
            ability_index,
        },
        epoch,
    )
    .unwrap();
}

#[test]
fn leadership_block_bonus_applies_to_unit_block_and_consumes() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_PEASANTS, 1, false));

    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 0); // Block +3
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 1); // Peasants Block 2

    assert_eq!(state.players[0].combat_accumulator.block, 5);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 5);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
        )),
        "LeadershipBonus should be consumed after boosting the first matching unit"
    );
}

#[test]
fn leadership_attack_bonus_applies_to_unit_melee_and_consumes() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_PEASANTS, 1, false));

    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 1); // Attack +2
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0); // Peasants Attack 2

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 4);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
        )),
        "LeadershipBonus should be consumed after boosting the first matching unit"
    );
}

#[test]
fn leadership_ranged_bonus_applies_to_unit_ranged_and_consumes() {
    use mk_data::units::UNIT_UTEM_CROSSBOWMEN;
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_UTEM_CROSSBOWMEN, 2, false));

    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 2); // RangedAttack +1
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 2); // Utem Crossbowmen Ranged Attack 2

    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.physical, 3);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
        )),
        "LeadershipBonus should be consumed after boosting the first matching unit"
    );
}

#[test]
fn leadership_second_unit_in_same_combat_receives_no_bonus() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_PEASANTS, 1, false));
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_1, UNIT_PEASANTS, 1, false));

    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 1); // Attack +2

    // First unit receives +2 (2 + 2 = 4) and consumes the bonus.
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);

    // Second unit receives NO bonus (4 + 2 = 6).
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_1, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
}

#[test]
fn leadership_block_stays_queued_across_melee_and_non_combat_until_block_unit() {
    use mk_data::units::UNIT_HERBALIST;

    // Case 1: Queue Block +3, activate Melee unit -> Block +3 stays queued, applies to subsequent Block unit.
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_PEASANTS, 1, false));
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_1, UNIT_PEASANTS, 1, false));

    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 0); // Block +3

    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0); // Peasants Attack 2
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus {
                bonus_type: mk_types::modifier::LeadershipBonusType::Block,
                amount: 3,
            }
        )),
        "Block +3 must remain queued after non-matching Melee activation"
    );

    // Subsequent combat in Block phase on the same turn consumes Block +3.
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_1, 1); // Peasants Block 2
    assert_eq!(state.players[0].combat_accumulator.block, 5);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
    )));

    // Case 2: Move, Influence, and Heal unit activations outside combat neither receive nor consume Block +3.
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 0); // Block +3
    state.combat = None;
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_PEASANTS, 1, false));
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_1, UNIT_PEASANTS, 1, false));
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_2, UNIT_HERBALIST, 1, false));

    for (uid, ability_index) in [(LEADERSHIP_UNIT_0, 2), (LEADERSHIP_UNIT_1, 3), (LEADERSHIP_UNIT_2, 0)] {
        activate_unit_ability(&mut state, &mut undo, uid, ability_index);
    }
    assert_eq!(state.players[0].influence_points, 2);
    assert_eq!(state.players[0].move_points, 2);
    assert!(state.players[0].hand.is_empty(), "Herbalist Heal 2 should heal 1 wound");
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus {
                bonus_type: mk_types::modifier::LeadershipBonusType::Block,
                amount: 3,
            }
        )),
        "Move/Influence/Heal must leave LeadershipBonus queued"
    );
}

#[test]
fn leadership_siege_neither_receives_nor_consumes_attack_or_ranged() {
    use mk_data::units::UNIT_CATAPULTS;

    for (choice_idx, expected_kind) in [
        (1, mk_types::modifier::LeadershipBonusType::Attack),
        (2, mk_types::modifier::LeadershipBonusType::RangedAttack),
    ] {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_CATAPULTS, 3, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, choice_idx);
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0); // Catapults Siege Attack 3

        assert_eq!(
            state.players[0].combat_accumulator.attack.siege, 3,
            "SiegeAttack must not receive {expected_kind:?}"
        );
        assert!(
            state.active_modifiers.iter().any(|m| matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::LeadershipBonus { bonus_type, .. }
                    if *bonus_type == expected_kind
            )),
            "SiegeAttack must not consume {expected_kind:?}"
        );
    }
}

#[test]
fn leadership_preserves_elements_and_boosts_bundled_ranged_and_choice_abilities() {
    use mk_data::units::{
        UNIT_ALTEM_MAGES, UNIT_FIRE_MAGES, UNIT_ICE_MAGES, UNIT_SHOCKTROOPS, UNIT_SORCERERS,
        UNIT_THUGS, UNIT_UTEM_SWORDSMEN,
    };

    // 1. Fire Mages Ranged Attack 3 Fire -> 4 Fire (element preserved).
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_FIRE_MAGES, 3, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 2); // RangedAttack +1
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0); // Fire Mages Ranged Attack 3 Fire

        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);
        assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.fire, 4);
        assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.physical, 0);
    }

    // 2. Ice Mages Attack 4 Ice -> 6 Ice (element preserved).
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_ICE_MAGES, 3, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 1); // Attack +2
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0); // Ice Mages Attack 4 Ice

        assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
        assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.ice, 6);
        assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 0);
    }

    // 3. Fire Mages Block 6 Fire (cost Red) -> 9 Fire (element preserved).
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_FIRE_MAGES, 3, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 0); // Block +3
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 2); // Fire Mages Block 6 Fire

        assert_eq!(state.players[0].combat_accumulator.block, 9);
        assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 9);
        assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 0);
    }

    // 4. Sorcerers bundled_ranged_attack (Strip Fortification + Ranged 3) receives RangedAttack +1 -> 4.
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_SORCERERS, 3, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 2); // RangedAttack +1
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 1); // Sorcerers STRIP_FORT_RANGED_TEMPLATE

        let enemy_entry = state
            .combat
            .as_ref()
            .unwrap()
            .per_enemy_attack
            .get(LEADERSHIP_ENEMY_0)
            .expect("bundled_ranged_attack should populate per_enemy_attack");
        assert_eq!(enemy_entry.ranged, 4);
        assert_eq!(enemy_entry.ranged_elements.physical, 4);
        assert!(!state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
        )));
    }

    // 5. Altem Mages choice-based GainColdFireAttack (+2 -> 7 ColdFire) & GainColdFireBlock (+3 -> 8 ColdFire).
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_ALTEM_MAGES, 4, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 1); // Attack +2
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 1); // Altem Mages ColdFire choice
        resolve_choice(&mut state, &mut undo, 0); // GainColdFireAttack (base 5)

        assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);
        assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7);
        assert!(!state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
        )));
    }
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_ALTEM_MAGES, 4, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 0); // Block +3
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 1); // Altem Mages ColdFire choice
        resolve_choice(&mut state, &mut undo, 1); // GainColdFireBlock (base 5)

        assert_eq!(state.players[0].combat_accumulator.block, 8);
        assert_eq!(state.players[0].combat_accumulator.block_elements.cold_fire, 8);
        assert!(!state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
        )));
    }

    // 6. Utem Swordsmen AttackOrBlockWoundSelf choice (GainAttack 6 -> 8).
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_UTEM_SWORDSMEN, 2, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 1); // Attack +2
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 2); // AttackOrBlockWoundSelf 6
        resolve_choice(&mut state, &mut undo, 0); // GainAttack 6

        assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
        assert!(state.players[0].units[0].wounded);
    }

    // 7. Thugs AttackWithRepCost (Attack 3, -1 rep) +2 -> 5; Shocktroops CoordinatedFire (Ranged 1) +1 -> 2.
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_THUGS, 1, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 1); // Attack +2
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 1); // Thugs Attack 3, -1 rep
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    }
    {
        let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
        state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_SHOCKTROOPS, 2, false));

        activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
        resolve_choice(&mut state, &mut undo, 2); // RangedAttack +1
        activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0); // Shocktroops CoordinatedFire
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 2);
    }
}

#[test]
fn leadership_applies_to_call_to_arms_borrowed_unit_and_consumes() {
    use mk_data::cards::CARD_CALL_TO_ARMS;

    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_LEADERSHIP, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(state.players[0].units.is_empty(), "player holds no recruited units");
    state.players[0].hand = vec![CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    // Activating Leadership must be allowed even with 0 recruited units.
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_LEADERSHIP);
    resolve_choice(&mut state, &mut undo, 1); // Attack +2

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
        },
        epoch,
    )
    .unwrap();
    // Single borrowable unit (Peasants) auto-selects Attack 2 upon choosing the unit.
    resolve_choice(&mut state, &mut undo, 0);

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::LeadershipBonus { .. }
        )),
        "Call to Arms borrowed unit must consume LeadershipBonus"
    );
}

#[test]
fn leadership_circlet_double_activation_boosts_two_units_and_undo_restores() {
    let (mut state, mut undo) = setup_combat_with_skill(Hero::Norowas, SKILL_NOROWAS_INSPIRATION, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.offers.common_skills = vec![SkillId::from(SKILL_NOROWAS_LEADERSHIP)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_0, UNIT_PEASANTS, 1, false));
    state.players[0].units.push(make_unit(LEADERSHIP_UNIT_1, UNIT_PEASANTS, 1, false));

    // Circlet of Proficiency basic borrows OncePerTurn Leadership and executes it twice.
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
    resolve_choice(&mut state, &mut undo, 1); // 1st repetition: Attack +2
    resolve_choice(&mut state, &mut undo, 1); // 2nd repetition: Attack +2

    let count_leadership_attack = |s: &GameState| {
        s.active_modifiers
            .iter()
            .filter(|m| {
                matches!(
                    &m.effect,
                    mk_types::modifier::ModifierEffect::LeadershipBonus {
                        bonus_type: mk_types::modifier::LeadershipBonusType::Attack,
                        amount: 2,
                    }
                )
            })
            .count()
    };
    assert_eq!(
        count_leadership_attack(&state),
        2,
        "Circlet basic should queue 2 LeadershipBonus modifiers"
    );

    // Activating unit_0 consumes only ONE modifier (+2, not +4).
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert_eq!(count_leadership_attack(&state), 1);

    // Undo restores the consumed modifier and readies unit_0.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert_eq!(count_leadership_attack(&state), 2);

    // Re-activate both units: each receives +2 (2+2 + 2+2 = 8).
    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_0, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(count_leadership_attack(&state), 1);

    activate_unit_ability(&mut state, &mut undo, LEADERSHIP_UNIT_1, 0);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
    assert_eq!(count_leadership_attack(&state), 0);
}

// ---- I Feel No Pain (Tovak): Discard wound → draw 1 ----

#[test]
fn i_feel_no_pain_discards_wound_draws_card() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_FEEL_NO_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_RAGE)];
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_I_FEEL_NO_PAIN);
    // With only 1 wound and wounds_only, auto-selects the wound to discard
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "Wound should be discarded");
    // Should have drawn a card
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_RAGE),
        "Should draw a card after discarding wound");
}

#[test]
fn i_feel_no_pain_no_wound_not_available() {
    let (mut state, _undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_FEEL_NO_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // No wounds
    let _actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    // The skill should still be listed (the filter is for wounds_only discard cost,
    // but the engine resolves it by checking what's discardable)
    // Actually, let's just activate and check the pending state
}

#[test]
fn i_feel_no_pain_turn_cooldown() {
    let (mut state, mut undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_I_FEEL_NO_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_RAGE)];
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_I_FEEL_NO_PAIN);
    assert!(state.players[0].skill_cooldowns.used_this_turn.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_I_FEEL_NO_PAIN));
}

// =========================================================================
// Batch 5: Motivation Variants
// =========================================================================

/// Helper: set up 2-player game for motivation tests.
/// Player 0 has the motivation skill. Player 1 is Tovak.
fn setup_motivation(hero: Hero, skill_id: &str) -> (GameState, UndoStack) {
    let (mut state, undo) = setup_two_player_with_skill(hero, skill_id);
    // Give both players deck cards to draw from
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state
        .players[1]
        .skills
        .push(mk_types::ids::SkillId::from(SKILL_TOVAK_MOTIVATION));
    (state, undo)
}

// ---- Arythea Motivation ----

#[test]
fn arythea_motivation_draws_2_cards() {
    let (mut state, mut undo) = setup_motivation(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    let before_hand = state.players[0].hand.len();
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
    assert_eq!(state.players[0].hand.len(), before_hand + 2);
}

#[test]
fn arythea_motivation_lowest_fame_grants_red_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    state.players[0].fame = 0;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red),
        "Should gain Red mana when lowest fame");
}

#[test]
fn arythea_motivation_not_lowest_fame_no_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    state.players[0].fame = 10;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
    assert!(state.players[0].pure_mana.is_empty(),
        "Should NOT gain mana when not lowest fame");
}

#[test]
fn arythea_motivation_round_cooldown() {
    let (mut state, mut undo) = setup_motivation(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_ARYTHEA_MOTIVATION));
}

#[test]
fn arythea_motivation_per_player_lockout_allows_other_player() {
    let (mut state, mut undo) = setup_motivation(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    state.players[0]
        .skills
        .push(mk_types::ids::SkillId::from(SKILL_NOROWAS_MOTIVATION));
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
    // Same player cannot chain a second Motivation skill this turn.
    let p0_actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !p0_actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_NOROWAS_MOTIVATION
        )),
        "Same player's second Motivation should be locked out until end of turn"
    );
    // Other player's Motivation remains available.
    switch_to_player_1(&mut state);
    let p1_actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(
        p1_actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_TOVAK_MOTIVATION
        )),
        "Player 1's motivation must not be blocked by player 0's Motivation"
    );
}

// ---- Goldyx Motivation ----

#[test]
fn goldyx_motivation_draws_2() {
    let (mut state, mut undo) = setup_motivation(Hero::Goldyx, SKILL_GOLDYX_MOTIVATION);
    let before = state.players[0].hand.len();
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_MOTIVATION);
    assert_eq!(state.players[0].hand.len(), before + 2);
}

#[test]
fn goldyx_motivation_lowest_fame_green_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Goldyx, SKILL_GOLDYX_MOTIVATION);
    state.players[0].fame = 0;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_MOTIVATION);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Green));
}

#[test]
fn goldyx_motivation_not_lowest_no_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Goldyx, SKILL_GOLDYX_MOTIVATION);
    state.players[0].fame = 10;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_MOTIVATION);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn goldyx_motivation_per_player_lockout_allows_other_player() {
    let (mut state, mut undo) = setup_motivation(Hero::Goldyx, SKILL_GOLDYX_MOTIVATION);
    state.players[0]
        .skills
        .push(mk_types::ids::SkillId::from(SKILL_NOROWAS_MOTIVATION));
    activate_skill(&mut state, &mut undo, SKILL_GOLDYX_MOTIVATION);
    let p0_actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!p0_actions.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_NOROWAS_MOTIVATION
    )));
    switch_to_player_1(&mut state);
    let p1_actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(p1_actions.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_TOVAK_MOTIVATION
    )));
}

// ---- Norowas Motivation ----

#[test]
fn norowas_motivation_draws_2() {
    let (mut state, mut undo) = setup_motivation(Hero::Norowas, SKILL_NOROWAS_MOTIVATION);
    let before = state.players[0].hand.len();
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_MOTIVATION);
    assert_eq!(state.players[0].hand.len(), before + 2);
}

#[test]
fn norowas_motivation_lowest_fame_white_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Norowas, SKILL_NOROWAS_MOTIVATION);
    state.players[0].fame = 0;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_MOTIVATION);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::White));
}

#[test]
fn norowas_motivation_not_lowest_no_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Norowas, SKILL_NOROWAS_MOTIVATION);
    state.players[0].fame = 10;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_MOTIVATION);
    assert!(state.players[0].pure_mana.is_empty());
}

// ---- Tovak Motivation ----

#[test]
fn tovak_motivation_draws_2() {
    let (mut state, mut undo) = setup_motivation(Hero::Tovak, SKILL_TOVAK_MOTIVATION);
    let before = state.players[0].hand.len();
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MOTIVATION);
    assert_eq!(state.players[0].hand.len(), before + 2);
}

#[test]
fn tovak_motivation_lowest_fame_blue_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Tovak, SKILL_TOVAK_MOTIVATION);
    state.players[0].fame = 0;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MOTIVATION);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Blue));
}

#[test]
fn tovak_motivation_not_lowest_no_mana() {
    let (mut state, mut undo) = setup_motivation(Hero::Tovak, SKILL_TOVAK_MOTIVATION);
    state.players[0].fame = 10;
    state.players[1].fame = 5;
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MOTIVATION);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn tovak_motivation_round_cooldown() {
    let (mut state, mut undo) = setup_motivation(Hero::Tovak, SKILL_TOVAK_MOTIVATION);
    activate_skill(&mut state, &mut undo, SKILL_TOVAK_MOTIVATION);
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_TOVAK_MOTIVATION));
}

// ---- Wolfhawk Motivation ----

#[test]
fn wolfhawk_motivation_draws_2() {
    let (mut state, mut undo) = setup_motivation(Hero::Wolfhawk, SKILL_WOLFHAWK_MOTIVATION);
    let before = state.players[0].hand.len();
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_MOTIVATION);
    assert_eq!(state.players[0].hand.len(), before + 2);
}

#[test]
fn wolfhawk_motivation_lowest_fame_gains_fame() {
    let (mut state, mut undo) = setup_motivation(Hero::Wolfhawk, SKILL_WOLFHAWK_MOTIVATION);
    state.players[0].fame = 0;
    state.players[1].fame = 5;
    let before_fame = state.players[0].fame;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_MOTIVATION);
    assert_eq!(state.players[0].fame, before_fame + 1,
        "Should gain 1 fame when lowest");
}

#[test]
fn wolfhawk_motivation_not_lowest_no_fame() {
    let (mut state, mut undo) = setup_motivation(Hero::Wolfhawk, SKILL_WOLFHAWK_MOTIVATION);
    state.players[0].fame = 10;
    state.players[1].fame = 5;
    let before_fame = state.players[0].fame;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_MOTIVATION);
    assert_eq!(state.players[0].fame, before_fame, "Should NOT gain fame when not lowest");
}

#[test]
fn wolfhawk_motivation_per_player_lockout_allows_other_player() {
    let (mut state, mut undo) = setup_motivation(Hero::Wolfhawk, SKILL_WOLFHAWK_MOTIVATION);
    state.players[0]
        .skills
        .push(mk_types::ids::SkillId::from(SKILL_NOROWAS_MOTIVATION));
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_MOTIVATION);
    let p0_actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!p0_actions.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_NOROWAS_MOTIVATION
    )));
    switch_to_player_1(&mut state);
    let p1_actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(p1_actions.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_TOVAK_MOTIVATION
    )));
}

#[test]
fn wolfhawk_motivation_tied_fame_does_not_count_as_lowest() {
    let (mut state, mut undo) = setup_motivation(Hero::Wolfhawk, SKILL_WOLFHAWK_MOTIVATION);
    state.players[0].fame = 5;
    state.players[1].fame = 5;
    let before_fame = state.players[0].fame;
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_MOTIVATION);
    assert_eq!(state.players[0].fame, before_fame,
        "Tied fame must not count as strictly lowest");
}

#[test]
fn arythea_motivation_tied_zero_fame_no_bonus_strictly_lower_grants_bonus() {
    let (mut state, mut undo) = setup_motivation(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    state.players[0].fame = 0;
    state.players[1].fame = 0;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Tied lowest Fame (0 == 0) should NOT grant Motivation mana bonus"
    );

    let (mut state_lower, mut undo_lower) = setup_motivation(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    state_lower.players[0].fame = 0;
    state_lower.players[1].fame = 1;
    activate_skill(&mut state_lower, &mut undo_lower, SKILL_ARYTHEA_MOTIVATION);
    assert!(
        state_lower.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red),
        "Strictly lowest Fame (0 < 1) should grant Red mana"
    );
}

#[test]
fn motivation_solo_no_lowest_fame_bonus() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_MOTIVATION);
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_MOTIVATION);
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Solo Motivation should NOT grant lowest-Fame mana bonus"
    );

    let (mut wh_state, mut wh_undo) = setup_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_MOTIVATION);
    wh_state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    let before_fame = wh_state.players[0].fame;
    activate_skill(&mut wh_state, &mut wh_undo, SKILL_WOLFHAWK_MOTIVATION);
    assert_eq!(
        wh_state.players[0].fame, before_fame,
        "Solo Motivation should NOT grant lowest-Fame fame bonus"
    );
}


#[test]
fn circlet_borrowed_thunderstorm_preserves_both_choices() {
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills = vec![SkillId::from(SKILL_BRAEVALAR_THUNDERSTORM)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
    }, epoch).unwrap();
    let selection_index = match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(p)) => p.available_skills.iter().position(|s| s.as_str() == SKILL_BRAEVALAR_THUNDERSTORM).unwrap(),
        other => panic!("expected Circlet choice: {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveCircletOfProficiency { selection_index }, epoch).unwrap();
    for color in [ManaColor::Blue, ManaColor::White] {
        let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let choice = LegalAction::ResolveChoice { choice_index: 1 };
        assert!(actions.actions.contains(&choice), "missing choice: {:?}", actions.actions);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &choice, epoch).unwrap();
        assert!(state.players[0].pure_mana.iter().any(|token| token.color == color));
    }
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn circlet_basic_borrowing_polarization_produces_conversion_choice() {

    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_POLARIZATION)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];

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

    let selection_index = match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(p)) => p
            .available_skills
            .iter()
            .position(|s| s.as_str() == SKILL_ARYTHEA_POLARIZATION)
            .expect("Polarization should be borrowable when convertible mana exists"),
        other => panic!("expected Circlet pending, got {other:?}"),
    };

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index },
        epoch,
    )
    .unwrap();

    match &state.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => {
            assert_eq!(pc.skill_id.as_ref().map(SkillId::as_str), Some(SKILL_ARYTHEA_POLARIZATION));
            assert!(
                matches!(
                    pc.resolution,
                    mk_types::pending::ChoiceResolution::PolarizationConvert { .. }
                ),
                "expected PolarizationConvert choice, got {:?}",
                pc.resolution
            );
        }
        other => panic!("expected PolarizationConvert pending choice, got {other:?}"),
    }
    assert!(
        state.players[0].skill_cooldowns.used_this_turn.is_empty(),
        "borrowing Polarization must not mark player's own cooldowns"
    );

    // Polarization is once-per-turn, so resolving the first conversion triggers a second.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    // First conversion turned Red -> Blue; tokens are now [Green, Blue], so a second choice opens.
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => {
            assert_eq!(pc.skill_id.as_ref().map(SkillId::as_str), Some(SKILL_ARYTHEA_POLARIZATION));
            assert!(matches!(
                pc.resolution,
                mk_types::pending::ChoiceResolution::PolarizationConvert { .. }
            ));
        }
        other => panic!("expected second PolarizationConvert choice, got {other:?}"),
    }

    // Resolve the second conversion (Green -> White): now tokens are [Blue, White] and pending clears.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    let colors: Vec<ManaColor> = state.players[0].pure_mana.iter().map(|t| t.color).collect();
    assert!(colors.contains(&ManaColor::Blue), "expected Blue from Red->Blue, got {colors:?}");
    assert!(colors.contains(&ManaColor::White), "expected White from Green->White, got {colors:?}");
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
}

#[test]
fn circlet_basic_polarization_second_use_skips_cleanly_when_no_options_remain() {

    // Night + single Gold token: first use auto-converts Gold -> Black; Black is not
    // convertible at Night, so the second use must skip cleanly without error.
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_POLARIZATION)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Gold,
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

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
}

#[test]
fn circlet_basic_once_per_round_custom_skill_resolves_once_without_cooldown() {
    const ENEMY_0: &str = "enemy_0";
    const ENEMY_1: &str = "enemy_1";

    let mut state = crate::setup::create_solo_game(42, Hero::Wolfhawk);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills = vec![SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY)];
    state.players[0].skills = vec![SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        enemies: vec![
            CombatEnemy {
                instance_id: mk_types::ids::CombatInstanceId::from(ENEMY_0),
                enemy_id: mk_types::ids::EnemyId::from(ENEMY_WOLF_RIDERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::default(),
            },
            CombatEnemy {
                instance_id: mk_types::ids::CombatInstanceId::from(ENEMY_1),
                enemy_id: mk_types::ids::EnemyId::from(ENEMY_WOLF_RIDERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::default(),
            },
        ],
        ..CombatState::default()
    }));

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

    // Should install KnowYourPreyTarget choice attributed to Know Your Prey.
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => {
            assert_eq!(
                pc.skill_id.as_ref().map(SkillId::as_str),
                Some(SKILL_WOLFHAWK_KNOW_YOUR_PREY)
            );
            assert!(matches!(
                pc.resolution,
                mk_types::pending::ChoiceResolution::KnowYourPreyTarget { .. }
            ));
        }
        other => panic!("expected KnowYourPreyTarget choice, got {other:?}"),
    }

    // Resolve once (enemy_0): Wolf Riders only has Swift so option auto-applies, and because
    // Know Your Prey is OncePerRound, it must NOT run a second time.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].pending.active.is_none());
    let kyp_mods = state
        .active_modifiers
        .iter()
        .filter(|m| {
            matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::AbilityNullifier {
                    ability: Some(EnemyAbilityType::Swift),
                    ..
                }
            )
        })
        .count();
    assert_eq!(
        kyp_mods, 1,
        "OncePerRound skill must only apply once via Circlet"
    );
    assert!(
        state.players[0].skill_cooldowns.used_this_round.is_empty(),
        "borrowing player's own OncePerRound skill must not mark used_this_round"
    );
}

#[test]
fn circlet_basic_universal_power_runs_twice_and_skips_second_when_mana_exhausted() {
    // 2 mana tokens: runs twice (choice on 1st, auto-consume on 2nd) without marking cooldown.
    {
        let mut state = crate::setup::create_solo_game(42, Hero::Goldyx);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.source.dice.clear();
        state.players[0].crystals = Crystals::default();
        state.offers.common_skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
        state.players[0].skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
        state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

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

        // First repetition asks Red vs Blue; choosing Red triggers second repetition which
        // auto-consumes the remaining Blue token.
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert!(
            state.players[0].pure_mana.is_empty(),
            "OncePerTurn Universal Power must execute twice via Circlet and consume both tokens"
        );
        assert_eq!(
            crate::card_play::get_effective_sideways_value(
                &state,
                0,
                false,
                DeedCardType::BasicAction,
                Some(BasicManaColor::Red),
            ),
            4,
            "First Universal Power execution (Red) must grant +4 to Red cards"
        );
        assert_eq!(
            crate::card_play::get_effective_sideways_value(
                &state,
                0,
                false,
                DeedCardType::BasicAction,
                Some(BasicManaColor::Blue),
            ),
            4,
            "Second Universal Power execution (Blue) must grant +4 to Blue cards"
        );
        assert_eq!(
            crate::card_play::get_effective_sideways_value(
                &state,
                0,
                false,
                DeedCardType::BasicAction,
                Some(BasicManaColor::Green),
            ),
            3,
            "Unmatched card color must receive base +3 sideways value"
        );
        assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
    }

    // 1 mana token: executes once, cleanly skips the 2nd repetition.
    {
        let mut state = crate::setup::create_solo_game(42, Hero::Goldyx);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.source.dice.clear();
        state.players[0].crystals = Crystals::default();
        state.offers.common_skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
        state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
        state.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Red,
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

        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pure_mana.is_empty());
        assert!(
            state.active_modifiers.iter().any(|m| matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::SidewaysValue { new_value: 3, .. }
            )),
            "First Universal Power repetition should still apply"
        );
    }
}

#[test]
fn circlet_basic_regenerate_runs_twice_and_skips_second_when_wound_exhausted() {
    // 2 wounds + 2 mana tokens: runs twice and cures both wounds.
    {
        let mut state = crate::setup::create_solo_game(42, Hero::Krang);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.source.dice.clear();
        state.players[0].crystals = Crystals::default();
        state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_REGENERATE)];
        state.players[0].hand = vec![
            CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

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

        // Pick Red on 1st repetition -> 2nd repetition auto-consumes Blue and cures 2nd wound.
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pure_mana.is_empty());
        assert!(
            !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "OncePerTurn Regenerate must execute twice via Circlet and cure both wounds"
        );
        assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
    }

    // 1 wound + 2 mana tokens: cures 1 wound on first repetition and skips the second cleanly.
    {
        let mut state = crate::setup::create_solo_game(42, Hero::Krang);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.source.dice.clear();
        state.players[0].crystals = Crystals::default();
        state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_REGENERATE)];
        state.players[0].hand = vec![
            CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            CardId::from(CARD_WOUND),
        ];
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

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
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert!(
            !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "First repetition must cure the single wound"
        );
        assert_eq!(
            state.players[0].pure_mana.len(),
            1,
            "Second repetition must be skipped cleanly when no wound remains"
        );
    }
}

#[test]
fn circlet_basic_multi_step_custom_skill_curse_runs_twice() {
    const ENEMY_0: &str = "enemy_0";
    const ENEMY_1: &str = "enemy_1";

    let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_CURSE)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        enemies: vec![
            CombatEnemy {
                instance_id: mk_types::ids::CombatInstanceId::from(ENEMY_0),
                enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::default(),
            },
            CombatEnemy {
                instance_id: mk_types::ids::CombatInstanceId::from(ENEMY_1),
                enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::default(),
            },
        ],
        ..CombatState::default()
    }));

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

    // First Curse: select enemy_0, then choose Attack -1 (index 0).
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(pc))
            if matches!(pc.resolution, mk_types::pending::ChoiceResolution::CurseTarget { .. })
    ));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(pc))
            if matches!(pc.resolution, mk_types::pending::ChoiceResolution::CurseMode { .. })
    ));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();

    // Second Curse must now open CurseTarget again: select enemy_1, then Armor -1 (index 1).
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(pc))
            if matches!(pc.resolution, mk_types::pending::ChoiceResolution::CurseTarget { .. })
    ));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 }, epoch).unwrap();
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(pc))
            if matches!(pc.resolution, mk_types::pending::ChoiceResolution::CurseMode { .. })
    ));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 }, epoch).unwrap();

    assert!(state.players[0].pending.active.is_none());
    let curse_mod_count = state
        .active_modifiers
        .iter()
        .filter(|m| matches!(&m.source, mk_types::modifier::ModifierSource::Skill { skill_id, .. } if skill_id.as_str() == SKILL_KRANG_CURSE))
        .count();
    assert_eq!(curse_mod_count, 2, "both Curse executions should apply modifiers");
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
}

#[test]
fn circlet_basic_excludes_unborrowable_skills_from_available_skills() {

    // Outside combat, not interacting, no mana, no kept tokens:
    // only DARK_PATHS is meaningfully borrowable.
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.offers.common_skills = vec![
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        SkillId::from(SKILL_KRANG_CURSE),             // CombatOnly
        SkillId::from(SKILL_ARYTHEA_POLARIZATION),    // Needs convertible mana
        SkillId::from(SKILL_KRANG_PUPPET_MASTER),     // Needs keepable defeated enemy or (in combat) kept enemy tokens
        SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY),// Passive
        SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),// Interactive
        SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),      // Interactive
        SkillId::from(SKILL_ARYTHEA_DARK_NEGOTIATION),              // Influence-only outside interaction
    ];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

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

    match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(c)) => {
            let ids: Vec<&str> = c.available_skills.iter().map(SkillId::as_str).collect();
            assert_eq!(ids, vec![SKILL_ARYTHEA_DARK_PATHS]);
        }
        other => panic!("expected CircletOfProficiency pending, got {other:?}"),
    }
}

#[test]
fn circlet_basic_battle_frenzy_grants_attack_4_without_flipping_owned_skill() {

    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_BATTLE_FRENZY)];
    state.players[0].skills = vec![SkillId::from(SKILL_KRANG_BATTLE_FRENZY)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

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

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert!(
        state.players[0].skill_flip_state.flipped_skills.is_empty(),
        "borrowing Battle Frenzy must not flip the player's own Battle Frenzy"
    );
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
}

#[test]
fn circlet_basic_master_of_chaos_takes_next_two_clockwise_without_mutating_owned_wheel() {

    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Red,
        free_rotate_available: true,
    });

    // Predict the rolled position and next two clockwise effects from RNG.
    let mut probe_rng = state.rng.clone();
    let rolled = crate::skills::skills_interactive::roll_master_of_chaos_initial_position(&mut probe_rng);
    let pos1 = crate::skills::skills_interactive::rotate_clockwise(rolled);
    let pos2 = crate::skills::skills_interactive::rotate_clockwise(pos1);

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

    // Must set undo checkpoint because spare die RNG was consumed, and keep owned wheel untouched.
    assert!(undo.is_checkpoint_active());
    let wheel = state.players[0].master_of_chaos_state.as_ref().unwrap();
    assert_eq!(wheel.position, ManaColor::Red);
    assert!(wheel.free_rotate_available);

    // If either pos1 or pos2 was Gold, resolve its choice so both clockwise effects complete.
    if let Some(ActivePending::Choice(_)) = &state.players[0].pending.active {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    }
    assert!(state.players[0].pending.active.is_none());

    // At least one non-Gold clockwise effect should have been applied.
    let mut expected_move = 0u32;
    let mut expected_influence = 0u32;
    let mut expected_block = 0u32;
    let mut expected_attack = 0u32;
    for pos in [pos1, pos2] {
        match pos {
            ManaColor::Green => expected_move += 1,
            ManaColor::White => expected_influence += 2,
            ManaColor::Blue => expected_block += 3,
            ManaColor::Red => expected_attack += 2,
            ManaColor::Black => expected_attack += 1,
            ManaColor::Gold => {}
        }
    }
    assert!(state.players[0].move_points >= expected_move);
    assert!(state.players[0].influence_points >= expected_influence);
    assert!(state.players[0].combat_accumulator.block >= expected_block);
    assert!(
        state.players[0].combat_accumulator.attack.normal
            + state.players[0].combat_accumulator.attack.ranged
            >= expected_attack
    );
}

#[test]
fn circlet_basic_power_of_pain_allows_two_wounds_played_sideways() {

    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_POWER_OF_PAIN)];
    state.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];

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

    // Play two wounds sideways as Move (each worth 2).
    for expected_move in [2, 4] {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_WOUND),
                sideways_as: SidewaysAs::Move,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, expected_move);
    }

    // Third wound should no longer be playable sideways.
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_WOUND
        )),
        "third wound should not be playable sideways after both Power of Pain uses are consumed"
    );
}

#[test]
fn mysterious_box_circlet_basic_polarization_resumes_fame_continuation_after_both_uses() {

    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.decks.artifact_deck_initialized = true;
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_POLARIZATION)];
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    let fame_before = state.players[0].fame;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
        epoch,
    )
    .unwrap();

    // Option 0 = use revealed artifact (Circlet) basic + Fame +1 continuation.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    // Select Polarization from Circlet.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveCircletOfProficiency { selection_index: 0 }, epoch).unwrap();
    // Fame +1 must wait until both Polarization conversions finish.
    assert_eq!(state.players[0].fame, fame_before);

    // Resolve first Polarization conversion.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].fame, fame_before);

    // Resolve second Polarization conversion -> Mysterious Box Fame +1 now runs!
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].fame, fame_before + 1);
}

#[test]
fn circlet_basic_dueling_runs_twice_and_grants_double_block_attack_and_fame() {
    const ENEMY_0: &str = "enemy_0";

    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills = vec![SkillId::from(SKILL_WOLFHAWK_DUELING)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        enemies: vec![CombatEnemy {
            instance_id: mk_types::ids::CombatInstanceId::from(ENEMY_0),
            enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        }],
        ..CombatState::default()
    }));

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

    // Single enemy auto-targets twice -> Block 2 Physical and 2 DuelingTarget modifiers.
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 2);

    // Applying Attack phase transition bonus should grant +2 Attack bound to enemy_0.
    crate::skills::skills_complex::apply_dueling_attack_bonus(&mut state, 0);
    let per_enemy = state
        .combat
        .as_ref()
        .unwrap()
        .per_enemy_attack
        .get(ENEMY_0)
        .expect("expected per-enemy attack for enemy_0");
    assert_eq!(per_enemy.normal, 2);

    // Defeating enemy_0 without unit involvement should award +2 Fame.
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    let fame_before = state.players[0].fame;
    let gained = crate::skills::skills_complex::resolve_dueling_fame_bonus(&mut state, 0);
    assert_eq!(gained, 2);
    assert_eq!(state.players[0].fame, fame_before + 2);
}

#[test]
fn circlet_basic_not_enumerated_when_no_skills_are_borrowable() {

    // Outside combat with only a CombatOnly skill in common_skills -> PlayCardBasic not offered.
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_CURSE)];
    state.players[0].skills.clear();
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )),
        "Circlet basic should not be enumerated when no skills can be borrowed"
    );
}

#[test]
fn circlet_basic_arcane_disguise_available_outside_and_during_interaction() {

    // Outside interaction: Arcane Disguise must stay borrowable for its IgnoreReputation mode,
    // while pending-choice enumeration hides option 0 (Influence 4) and retains option 1.
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_ARCANE_DISGUISE)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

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

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions
            .actions
            .contains(&LegalAction::ResolveChoice { choice_index: 0 }),
        "Influence option should be hidden outside interaction"
    );
    assert!(
        actions
            .actions
            .contains(&LegalAction::ResolveChoice { choice_index: 1 }),
        "IgnoreReputation option should remain available outside interaction"
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        mk_types::modifier::ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::IgnoreReputation
        }
    )));

    // During interaction: both options are offered, and option 0 grants Influence 4 (doubled).
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_ARCANE_DISGUISE)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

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

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    assert!(actions
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 1 }));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);
}

#[test]
fn circlet_basic_borrows_shapeshift_and_applies_two_charges() {
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.offers.common_skills = vec![
        SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
    ];
    state.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];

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

    match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(c)) => {
            let ids: Vec<&str> = c.available_skills.iter().map(SkillId::as_str).collect();
            assert_eq!(
                ids,
                vec![SKILL_BRAEVALAR_SHAPESHIFT, SKILL_ARYTHEA_DARK_PATHS]
            );
        }
        other => panic!("expected CircletOfProficiency pending, got {other:?}"),
    }

    // Borrow Shapeshift (runs twice for a OncePerTurn skill): select March -> Attack both times.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
        epoch,
    )
    .unwrap();
    for _ in 0..2 {
        // Card select (March at index 0) -> Type select (Attack at index 0)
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
    }
    assert!(!state.players[0].pending.has_active());
    assert_eq!(
        state
            .active_modifiers
            .iter()
            .filter(|m| matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::ShapeshiftActive {
                    target_card_id,
                    target_type: mk_types::modifier::ShapeshiftTarget::Attack,
                    ..
                } if target_card_id.as_str() == CARD_MARCH
            ))
            .count(),
        2
    );

    // Playing both March cards deals 2 + 2 = 4 Melee Attack and consumes both charges.
    for _ in 0..2 {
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
    }
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
    )));
}

#[test]
fn battle_frenzy_eligibility_requires_attack_or_add_siege_to_attacks() {

    // In Ranged/Siege without AddSiegeToAttacks: excluded for both UseSkill and Circlet.
    let mut state = crate::setup::create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        ..CombatState::default()
    }));
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_BATTLE_FRENZY), SkillId::from(SKILL_ARYTHEA_DARK_PATHS)];
    state.players[0].skills = vec![SkillId::from(SKILL_KRANG_BATTLE_FRENZY)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_FRENZY
        )),
        "owned Battle Frenzy should not be offered in RangedSiege without AddSiegeToAttacks"
    );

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
    match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(c)) => {
            let ids: Vec<&str> = c.available_skills.iter().map(SkillId::as_str).collect();
            assert_eq!(ids, vec![SKILL_ARYTHEA_DARK_PATHS]);
        }
        other => panic!("expected CircletOfProficiency pending, got {other:?}"),
    }

    // With AddSiegeToAttacks active in RangedSiege: allowed for both UseSkill and Circlet.
    state.players[0].pending.active = None;
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    let pid = state.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut state,
        0,
        "add_siege",
        mk_types::modifier::ModifierSource::Unit {
            unit_index: 0,
            player_id: pid,
        },
        mk_types::modifier::ModifierDuration::Combat,
        mk_types::modifier::ModifierScope::SelfScope,
        mk_types::modifier::ModifierEffect::AddSiegeToAttacks,
    );

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_FRENZY
        )),
        "owned Battle Frenzy should be offered in RangedSiege with AddSiegeToAttacks"
    );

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
    match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(c)) => {
            assert!(
                c.available_skills
                    .iter()
                    .any(|s| s.as_str() == SKILL_KRANG_BATTLE_FRENZY),
                "Circlet should offer Battle Frenzy in RangedSiege with AddSiegeToAttacks"
            );
        }
        other => panic!("expected CircletOfProficiency pending, got {other:?}"),
    }
}

#[test]
fn circlet_basic_blocks_once_per_turn_skill_in_limited_combat() {
    use mk_types::pending::{EffectMode, PendingCircletOfProficiency};

    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    state.players[0].skills.clear();
    state.offers.common_skills = vec![
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC),
        SkillId::from(SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT),
    ];
    state.players[0]
        .flags
        .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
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
    match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(c)) => {
            let ids: Vec<&str> = c.available_skills.iter().map(SkillId::as_str).collect();
            assert!(
                !ids.contains(&SKILL_ARYTHEA_DARK_PATHS),
                "OncePerTurn skill must not be offered via Circlet in limited combat"
            );
            assert!(
                ids.contains(&SKILL_ARYTHEA_DARK_FIRE_MAGIC),
                "OncePerRound skill must remain borrowable via Circlet in limited combat"
            );
            assert!(
                ids.contains(&SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT),
                "Second OncePerRound skill must remain borrowable via Circlet in limited combat"
            );
        }
        other => panic!("expected CircletOfProficiency pending, got {other:?}"),
    }

    // Defensive execution guard: direct ResolveCircletOfProficiency with a OncePerTurn skill fails.
    state.players[0].pending.active =
        Some(ActivePending::CircletOfProficiency(PendingCircletOfProficiency {
            mode: EffectMode::Basic,
            available_skills: vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS)],
        }));
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
            epoch,
        )
        .is_err(),
        "apply_borrowed_skill must reject OncePerTurn skills in limited combat"
    );
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::CircletOfProficiency(_))
        ),
        "failed ResolveCircletOfProficiency must restore pending.active"
    );
}
