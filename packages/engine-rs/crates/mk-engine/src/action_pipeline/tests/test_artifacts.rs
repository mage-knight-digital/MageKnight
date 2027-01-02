use super::*;
use mk_data::cards::{
    CARD_BOOK_OF_WISDOM, CARD_BOW_OF_STARSDAWN, CARD_CIRCLET_OF_PROFICIENCY, CARD_DRUIDIC_STAFF,
    CARD_FIREBALL, CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_REFRESHING_WALK, CARD_SOUL_HARVESTER,
    CARD_SWORD_OF_JUSTICE, CARD_TOME_OF_ALL_SPELLS, CARD_WOUND,
};
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_PATHS, SKILL_KRANG_MANA_ENHANCEMENT, SKILL_NOROWAS_BONDS_OF_LOYALTY,
    SKILL_NOROWAS_DAY_SHARPSHOOTING, SKILL_NOROWAS_FORWARD_MARCH, SKILL_NOROWAS_PRAYER_OF_WEATHER,
};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_GARGOYLE, ENEMY_PROWLERS, ENEMY_SHOCKTROOPS_GRAY, ENEMY_THUGS_GRAY,
};
use mk_data::enemy_piles::format_enemy_token_id;


#[test]
fn mysterious_box_awards_fame_after_book_of_wisdom_resolves() {
    let mut state = setup_playing_game(vec![CARD_MYSTERIOUS_BOX, CARD_MARCH]);
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_BOOK_OF_WISDOM)];
    state.decks.artifact_deck_initialized = true;
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck.clear();
    let initial_fame = state.players[0].fame;
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MYSTERIOUS_BOX));
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveChoice { choice_index: 0 }));
    assert!(matches!(state.players[0].pending.active, Some(ActivePending::BookOfWisdom(_))));
    assert_eq!(state.players[0].fame, initial_fame);
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveBookOfWisdom { selection_index: 0 }));
    assert_eq!(state.players[0].fame, initial_fame + 1);
    assert!(state.players[0].hand.iter().any(|card| card.as_str() == CARD_REFRESHING_WALK));
    assert!(!state.players[0].discard.iter().any(|card| card.as_str() == CARD_REFRESHING_WALK));
}

#[test]
fn book_of_wisdom_excludes_spells_from_both_modes() {
    for mode in [EffectMode::Basic, EffectMode::Powered] {
        let mut state = setup_playing_game(vec![CARD_FIREBALL, CARD_MARCH]);
        state.players[0].pending.active = Some(ActivePending::BookOfWisdom(
            mk_types::pending::PendingBookOfWisdom {
                source_card_id: CardId::from(CARD_BOOK_OF_WISDOM),
                mode,
                phase: BookOfWisdomPhase::SelectCard,
                thrown_card_color: None,
                available_offer_cards: Default::default(),
            },
        ));
        let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert!(!actions.actions.contains(&LegalAction::ResolveBookOfWisdom { selection_index: 0 }));
        assert!(actions.actions.contains(&LegalAction::ResolveBookOfWisdom { selection_index: 1 }));
        let before = serde_json::to_value(&state).unwrap();
        let epoch = state.action_epoch;
        let result = apply_legal_action(
            &mut state, &mut UndoStack::new(), 0,
            &LegalAction::ResolveBookOfWisdom { selection_index: 0 }, epoch,
        );
        assert!(result.is_err());
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
    }
}

#[test]
fn tome_of_all_spells_discards_selected_action_card() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(
        mk_types::pending::PendingTomeOfAllSpells {
            source_card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mode: EffectMode::Basic,
            phase: mk_types::pending::TomeOfAllSpellsPhase::SelectCard,
            discarded_color: None,
            available_spells: Vec::new(),
        },
    ));
    let mut undo = UndoStack::new();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
    assert!(!state.players[0].hand.iter().any(|card| card.as_str() == CARD_MARCH));
}

// =========================================================================
// Soul Harvester — crystal resolution tests
// =========================================================================

#[test]
fn soul_harvester_basic_grants_one_crystal() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();

    // Add SoulHarvesterCrystalTracking modifier (basic: limit 1)
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sh_1"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 1,
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // Simulate defeating 1 non-summoned enemy
    resolve_soul_harvester_crystals(&mut state, 0, &[false]);

    // Should have gained 1 crystal (Red, first non-max color)
    assert_eq!(state.players[0].crystals.red, 1);
}

#[test]
fn soul_harvester_basic_limits_to_one_even_with_multiple_defeats() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    let pid = state.players[0].id.clone();

    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sh_1"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 1,
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // 2 non-summoned enemies defeated
    resolve_soul_harvester_crystals(&mut state, 0, &[false, false]);

    // Only 1 crystal granted (basic limit)
    let total_crystals = state.players[0].crystals.red
        + state.players[0].crystals.blue
        + state.players[0].crystals.green
        + state.players[0].crystals.white;
    assert_eq!(total_crystals, 1);
}

#[test]
fn soul_harvester_powered_grants_one_per_defeat() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_DIGGERS, ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();

    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sh_p"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 99, // powered: unlimited
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // 3 non-summoned enemies
    resolve_soul_harvester_crystals(&mut state, 0, &[false, false, false]);

    let total_crystals = state.players[0].crystals.red
        + state.players[0].crystals.blue
        + state.players[0].crystals.green
        + state.players[0].crystals.white;
    assert_eq!(total_crystals, 3);
}

#[test]
fn soul_harvester_excludes_summoned_enemies() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    let pid = state.players[0].id.clone();

    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sh_s"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 99,
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // First is non-summoned, second IS summoned
    resolve_soul_harvester_crystals(&mut state, 0, &[false, true]);

    let total_crystals = state.players[0].crystals.red
        + state.players[0].crystals.blue
        + state.players[0].crystals.green
        + state.players[0].crystals.white;
    // Only 1 crystal (summoned enemy excluded)
    assert_eq!(total_crystals, 1);
}

#[test]
fn soul_harvester_no_modifier_does_nothing() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    // No modifier added
    resolve_soul_harvester_crystals(&mut state, 0, &[false]);

    let total = state.players[0].crystals.red
        + state.players[0].crystals.blue
        + state.players[0].crystals.green
        + state.players[0].crystals.white;
    assert_eq!(total, 0);
}

#[test]
fn soul_harvester_crystal_overflow_cycles_colors() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();

    // Max out red crystals
    state.players[0].crystals.red = 3;

    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sh_o"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 1,
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    resolve_soul_harvester_crystals(&mut state, 0, &[false]);

    // Red is maxed, so should get blue instead
    assert_eq!(state.players[0].crystals.red, 3); // still 3
    assert_eq!(state.players[0].crystals.blue, 1); // overflow to blue
}

#[test]
fn soul_harvester_decrements_limit() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();

    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sh_d"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 3,
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    resolve_soul_harvester_crystals(&mut state, 0, &[false, false]);

    // Limit should be decremented from 3 to 1 (2 consumed)
    let remaining = state.active_modifiers.iter().find_map(|m| {
        if let ModifierEffect::SoulHarvesterCrystalTracking { limit, .. } = &m.effect {
            Some(*limit)
        } else {
            None
        }
    });
    assert_eq!(remaining, Some(1));
}

// =========================================================================
// Combat Hook: DoublePhysicalAttacks (Sword of Justice powered)
// =========================================================================

fn add_double_physical_modifier(state: &mut GameState, player_idx: usize) {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("double_phys"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWORD_OF_JUSTICE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::DoublePhysicalAttacks,
        created_at_round: 1,
        created_by_player_id: pid,
    });
}

#[test]
fn powered_sword_of_justice_offers_and_resolves_attack_against_gargoyle() {

    let mut state = setup_combat_game(&[ENEMY_GARGOYLE]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE)];
    state.players[0].combat_accumulator.attack.normal = 2;
    state.players[0]
        .combat_accumulator
        .attack
        .normal_elements
        .physical = 2;

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardPowered { .. })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::SubsetSelect { index: 0 })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveAttack)
    });

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn double_physical_doubles_melee_physical_attack() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    add_double_physical_modifier(&mut state, 0);

    // Set 3 physical attack — with doubling becomes 6, enough to defeat prowlers (armor 3)
    state.players[0].combat_accumulator.attack.normal = 3;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 3;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn double_physical_does_not_double_elemental_attack() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    add_double_physical_modifier(&mut state, 0);

    // Only fire attack (2), doubled only affects physical
    state.players[0].combat_accumulator.attack.normal = 2;
    state.players[0].combat_accumulator.attack.normal_elements.fire = 2;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // 2 fire (not doubled) vs 3 armor → not defeated
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn double_physical_does_not_double_ranged_in_ranged_siege() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    // RangedSiege phase: DoublePhysicalAttacks only applies in Attack phase.
    state.players[0].combat_accumulator.attack.ranged = 2;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 2;
    add_double_physical_modifier(&mut state, 0);

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);

    // 2 physical (not doubled in RangedSiege) vs 3 armor → not defeated
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn double_physical_doubles_melee_ranged_and_siege_in_attack_phase() {
    for (combat_type, expected_ranged, expected_siege, expected_melee) in [
        (CombatType::Melee, 0u32, 0u32, 2u32),
        (CombatType::Ranged, 2u32, 0u32, 0u32),
        (CombatType::Siege, 0u32, 2u32, 0u32),
    ] {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let atk = &mut state.players[0].combat_accumulator.attack;
        atk.normal = expected_melee;
        atk.normal_elements.physical = expected_melee;
        atk.ranged = expected_ranged;
        atk.ranged_elements.physical = expected_ranged;
        atk.siege = expected_siege;
        atk.siege_elements.physical = expected_siege;
        add_double_physical_modifier(&mut state, 0);

        let enemy_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        let eval = crate::combat_resolution::evaluate_attack(
            &state,
            &state.players[0],
            std::slice::from_ref(&enemy_id),
            combat_type,
        )
        .unwrap();
        assert!(
            eval.result.success,
            "{combat_type:?} physical 2 doubled to 4 in Attack phase must defeat armor 3"
        );
        assert_eq!(eval.result.effective_attack, 4);
    }
}

#[test]
fn double_physical_without_modifier_no_doubling() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    // No modifier! 2 physical → stays 2

    state.players[0].combat_accumulator.attack.normal = 2;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 2;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // 2 < 3 armor → not defeated
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

// =========================================================================
// Combat Hook: BowPhaseFameTracking (Bow of Starsdawn powered)
// =========================================================================

fn add_bow_phase_fame_modifier(state: &mut GameState, player_idx: usize, fame_per: u32) {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("bow_fame"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BOW_OF_STARSDAWN),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BowPhaseFameTracking { fame_per_enemy: fame_per },
        created_at_round: 1,
        created_by_player_id: pid,
    });
}

#[test]
fn bow_phase_fame_awards_on_ranged_siege_transition() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    // RangedSiege phase — defeat with ranged
    add_bow_phase_fame_modifier(&mut state, 0, 2);

    state.players[0].combat_accumulator.attack.ranged = 10;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 10;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);

    let fame_before_transition = state.players[0].fame;
    // End RangedSiege phase → Block
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // Bow phase fame: 2 per enemy * 1 defeat = 2 extra
    assert_eq!(state.players[0].fame, fame_before_transition + 2);
}

#[test]
fn bow_phase_fame_zero_defeats_no_bonus() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    add_bow_phase_fame_modifier(&mut state, 0, 2);
    state.players[0].fame = 0;

    // No defeats — just transition
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // No defeat → no bonus fame
    assert_eq!(state.players[0].fame, 0);
}

#[test]
fn bow_phase_fame_multiple_defeats() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]);
    add_bow_phase_fame_modifier(&mut state, 0, 1);

    state.players[0].combat_accumulator.attack.ranged = 20;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 20;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 2);

    let fame_before = state.players[0].fame;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // 1 fame * 2 defeats = 2 bonus
    assert_eq!(state.players[0].fame, fame_before + 2);
}

// =========================================================================
// Cross-system: Combat modifier stacking
// =========================================================================

fn add_soul_harvester_modifier(state: &mut GameState, player_idx: usize, limit: u32) {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;
    let pid = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sh_stack"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit,
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
}

/// DoublePhysicalAttacks + FamePerEnemyDefeated both fire on the same attack.
#[test]
fn double_physical_and_fame_per_enemy_stack() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3, fame 2
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Both modifiers active
    add_double_physical_modifier(&mut state, 0);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("fame_bonus"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWORD_OF_JUSTICE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy: 1,
            exclude_summoned: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // 3 physical → doubled to 6, defeats prowlers (armor 3)
    state.players[0].combat_accumulator.attack.normal = 3;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 3;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    // Base fame (prowlers=2) + bonus (1 per enemy) = 3
    assert_eq!(state.players[0].fame, 3);
}

/// SoulHarvesterCrystalTracking + FamePerEnemyDefeated both fire on defeat.
#[test]
fn soul_harvester_and_fame_per_enemy_both_fire() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    // Both hooks active
    add_soul_harvester_modifier(&mut state, 0, 1);
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("fame_bonus_2"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWORD_OF_JUSTICE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy: 1,
            exclude_summoned: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);

    // Fame: base(2) + bonus(1) = 3
    assert_eq!(state.players[0].fame, 3);
    // Crystal: 1 crystal from soul harvester
    let total_crystals = state.players[0].crystals.red
        + state.players[0].crystals.blue
        + state.players[0].crystals.green
        + state.players[0].crystals.white;
    assert_eq!(total_crystals, 1, "Soul harvester should grant 1 crystal");
}

/// Combat-duration modifiers are removed after end_combat.
#[test]
fn combat_modifiers_expire_after_end_combat() {
    use mk_types::modifier::*;
    use mk_types::ids::ModifierId;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    let pid = state.players[0].id.clone();

    // Push two Combat-duration modifiers
    add_double_physical_modifier(&mut state, 0);
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("fame_combat"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWORD_OF_JUSTICE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy: 1,
            exclude_summoned: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    assert_eq!(
        state.active_modifiers.iter()
            .filter(|m| m.duration == ModifierDuration::Combat)
            .count(),
        2,
        "Should have 2 combat modifiers before end_combat"
    );

    // End combat by cycling through all phases:
    // RangedSiege → Block → AssignDamage → Attack → end
    let mut undo = UndoStack::new();
    // Phase 1: RangedSiege → Block
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    // Phase 2: Block → AssignDamage
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    // Phase 3: AssignDamage → Attack (takes damage as wounds)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    // Phase 4: Attack → end combat
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Both combat-duration modifiers should be expired
    assert_eq!(
        state.active_modifiers.iter()
            .filter(|m| m.duration == ModifierDuration::Combat)
            .count(),
        0,
        "Combat modifiers should be expired after end_combat"
    );
}

/// BowPhaseFameTracking fires at RangedSiege→Block transition,
/// before combat end would expire it.
#[test]
fn bow_phase_fame_fires_before_combat_modifier_expiry() {
    // Keep a second undefeated enemy so RangedSiege -> Block stays in combat
    // (single-enemy early collapse is covered by
    // `bow_phase_fame_fires_on_ranged_siege_collapse_without_double_counting`).
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_PROWLERS]); // armor 3 each
    add_bow_phase_fame_modifier(&mut state, 0, 2);

    // Defeat first enemy in RangedSiege
    state.players[0].combat_accumulator.attack.ranged = 10;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 10;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);

    // Confirm modifier exists before transition
    assert!(
        state.active_modifiers.iter().any(|m|
            matches!(&m.effect, mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. })
        ),
        "BowPhaseFameTracking should exist before phase transition"
    );

    let fame_before = state.players[0].fame;

    // Transition RangedSiege→Block (triggers bow phase fame)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // Bow phase fame awarded at transition: 2 * 1 defeat = 2
    assert_eq!(state.players[0].fame, fame_before + 2);

    // Modifier must expire at phase exit so it never pays again in later phases.
    assert!(
        !state.active_modifiers.iter().any(|m|
            matches!(&m.effect, mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. })
        ),
        "BowPhaseFameTracking must expire at RangedSiege -> Block phase exit"
    );
    assert_eq!(state.combat.as_ref().unwrap().phase_defeats, 0);
}

#[test]
fn bow_phase_fame_fires_on_ranged_siege_collapse_without_double_counting() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // fame 2, armor 3
    add_bow_phase_fame_modifier(&mut state, 0, 2);

    state.players[0].combat_accumulator.attack.ranged = 10;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 10;
    state.players[0].fame = 0;

    let mut undo = UndoStack::new();
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    assert_eq!(state.players[0].fame, 2, "Prowlers base fame awarded on defeat");

    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();

    assert!(state.combat.is_none(), "Single EndCombatPhase must exit combat on RangedSiege clear");
    assert_eq!(
        state.players[0].fame, 4,
        "Expected Prowlers fame (2) + BowPhaseFameTracking bonus (2) = 4"
    );
    assert!(
        res.events.iter().any(|e| matches!(
            e,
            GameEvent::CombatEnded {
                victory: Some(true),
                total_fame_gained: Some(4),
                enemies_defeated: Some(1),
                ..
            }
        )),
        "CombatEnded must report 4 once (not 6)"
    );
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. }
        )),
        "BowPhaseFameTracking modifier must expire after combat ends"
    );
}

// =========================================================================
// Sword of Justice — retroactive & mixed per-enemy Fame tests (#1367)
// =========================================================================

const TEST_ENEMY_0: &str = "enemy_0";
const TEST_ENEMY_1: &str = "enemy_1";
const TEST_ENEMY_2: &str = "enemy_2";
const TEST_SUMMONER_ID: &str = "enemy_summoner";
const TEST_MOD_DEFEAT_IF_BLOCKED: &str = "defeat_if_blocked_test";

fn play_sword_of_justice(state: &mut GameState, undo: &mut UndoStack, mode: EffectMode) {
    apply_enumerated(state, undo, |action| match mode {
        EffectMode::Basic => matches!(
            action,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SWORD_OF_JUSTICE
        ),
        EffectMode::Powered => matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWORD_OF_JUSTICE
        ),
    });
}

#[test]
fn sword_of_justice_awards_retroactive_fame_after_ranged_siege_defeat() {
    for (mode, hand) in [
        (EffectMode::Basic, vec![CARD_SWORD_OF_JUSTICE]),
        (EffectMode::Basic, vec![CARD_SWORD_OF_JUSTICE, CARD_WOUND]),
        (EffectMode::Basic, vec![CARD_SWORD_OF_JUSTICE, CARD_MARCH]),
        (EffectMode::Powered, vec![CARD_SWORD_OF_JUSTICE]),
    ] {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_THUGS_GRAY]);
        state.players[0].fame = 0;
        state.players[0].hand = hand.into_iter().map(CardId::from).collect();
        state.players[0].combat_accumulator.attack.ranged = 3;
        state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;

        let mut undo = UndoStack::new();
        execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
        assert_eq!(state.players[0].fame, 2);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);

        // RangedSiege -> Block, block second enemy to avoid extra wounds, -> AssignDamage -> Attack
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
        state.players[0].combat_accumulator.block_elements.physical = 5;
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 } if enemy_instance_id.as_str() == TEST_ENEMY_1)
        });
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

        play_sword_of_justice(&mut state, &mut undo, mode);
        // Basic Sword with a non-Wound card (March) now opens an optional 0..=1 SubsetSelection.
        if matches!(state.players[0].pending.active, Some(ActivePending::SubsetSelection(_))) {
            apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetConfirm));
        }
        assert_eq!(state.players[0].fame, 3);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 3);
    }
}

#[test]
fn sword_of_justice_block_phase_retroactive_fame_and_summoned_exclusion() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    // 1. BurningShieldMode::Destroy in Block phase -> Attack-phase basic Sword of Justice
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_THUGS_GRAY]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].fame = 0;
        state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE)];
        super::test_combat::push_burning_shield_modifier(
            &mut state, 0, BurningShieldMode::Destroy, 0,
        );
        state.players[0].combat_accumulator.block_elements.physical = 10;

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 } if enemy_instance_id.as_str() == TEST_ENEMY_0)
        });
        assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert_eq!(state.players[0].fame, 2);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);

        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));

        play_sword_of_justice(&mut state, &mut undo, EffectMode::Basic);
        assert_eq!(state.players[0].fame, 3);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 3);
    }

    // 2. DefeatIfBlocked in Block phase: non-summoned (+1 retroactive) vs summoned (0 retroactive)
    for (is_summoned, expected_fame) in [(false, 3u32), (true, 0u32)] {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_THUGS_GRAY]);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Block;
            if is_summoned {
                combat.enemies[0].summoned_by_instance_id =
                    Some(CombatInstanceId::from(TEST_SUMMONER_ID));
            }
        }
        state.players[0].fame = 0;
        state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE)];
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_DEFEAT_IF_BLOCKED),
            source: ModifierSource::Unit { unit_index: 0, player_id: pid.clone() },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy { enemy_id: TEST_ENEMY_0.to_string() },
            effect: ModifierEffect::DefeatIfBlocked,
            created_at_round: state.round,
            created_by_player_id: pid,
        });
        state.players[0].combat_accumulator.block_elements.physical = 10;

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 } if enemy_instance_id.as_str() == TEST_ENEMY_0)
        });
        state.players[0].combat_accumulator.block_elements.physical = 10;
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 } if enemy_instance_id.as_str() == TEST_ENEMY_1)
        });
        // Block -> AssignDamage settles DefeatIfBlocked; AssignDamage -> Attack
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
        assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);

        play_sword_of_justice(&mut state, &mut undo, EffectMode::Basic);
        assert_eq!(state.players[0].fame, expected_fame as i32);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, expected_fame);
    }
}

#[test]
fn sword_of_justice_mixed_retroactive_and_subsequent_defeats_no_double_count() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_THUGS_GRAY]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].fame = 0;
    state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE)];
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;

    let mut undo = UndoStack::new();
    // Defeat enemy 1 (prowlers, base fame 2) before playing Sword of Justice
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);

    // Play Sword of Justice -> +1 retroactive (no double counting of enemy 1)
    play_sword_of_justice(&mut state, &mut undo, EffectMode::Powered);
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 3);

    // Defeat enemy 2 (thugs_gray, base fame 2) -> +2 base + 1 forward-looking = +3
    state.players[0].combat_accumulator.attack.normal += 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 10;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    assert_eq!(state.players[0].fame, 6);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 6);
}

#[test]
fn sword_of_justice_other_player_keep_half_fame_and_undo_parity() {
    use mk_types::hex::HexCoord;

    let origin = HexCoord::new(0, 0);
    let keep_hex = HexCoord::new(1, 0);
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    super::test_combat::clear_all_hexes_for_plains(&mut state);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;
    state.players[0].fame = 0;
    state.players[0].hand = vec![CardId::from(CARD_SWORD_OF_JUSTICE)];
    state.players[1].position = Some(HexCoord::new(-1, 0));

    // Stack gray draw pile so Keep garrison is Shocktroops (fame = 3, unfortified, armor_elusive = 6).
    let shocktroops_token = format_enemy_token_id(ENEMY_SHOCKTROOPS_GRAY, 1);
    state.enemy_tokens.gray_draw.retain(|t| t.as_str() != shocktroops_token);
    state.enemy_tokens.gray_draw.insert(0, EnemyTokenId::from(shocktroops_token));

    let keep = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
    keep.site = Some(Site {
        site_type: SiteType::Keep,
        owner: Some(state.players[1].id.clone()),
        is_conquered: true,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    keep.shield_tokens.push(state.players[1].id.clone());

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move { target: keep_hex, cost: 2 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().combat_context, CombatContext::OtherPlayerFortifiedSite);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_required_for_conquest);

    // Defeat Shocktroops in RangedSiege with Siege attack
    state.players[0].combat_accumulator.attack.siege = 10;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 10;
    execute_attack(&mut state, &mut undo, CombatType::Siege, 1);
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 3);

    // Combat remains open in RangedSiege so optional plays (Sword of Justice) and Undo still work.
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

    // Play basic Sword of Justice -> +1 retroactive, then Undo restores pre-play values
    play_sword_of_justice(&mut state, &mut undo, EffectMode::Basic);
    assert_eq!(state.players[0].fame, 4);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 4);

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::Undo));
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, 3);

    // Re-play basic Sword of Justice and end combat in a single EndCombatPhase click
    play_sword_of_justice(&mut state, &mut undo, EffectMode::Basic);
    assert_eq!(state.players[0].fame, 4);

    let epoch = state.action_epoch;
    let res_end = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none(), "Single EndCombatPhase must exit combat once all enemies are defeated");
    // Shocktroops base fame (3 -> ceil(3/2) = 2) + Sword of Justice bonus (1, unhalved) = 3
    assert_eq!(state.players[0].fame, 3);
    super::test_combat::assert_combat_ended(&res_end.events, true, 1, 3);
}

#[test]
fn book_of_wisdom_preserves_internal_error_messages_on_invalid_phase_and_index() {
    let mut state = setup_playing_game(vec![CARD_FIREBALL, CARD_MARCH]);
    let mut undo = UndoStack::new();

    // No active pending
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveBookOfWisdom { selection_index: 0 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError(
            "ResolveBookOfWisdom: no active BookOfWisdom pending".to_string()
        )
    );

    // SelectCard: ineligible card (Spell)
    state.players[0].pending.active = Some(ActivePending::BookOfWisdom(
        mk_types::pending::PendingBookOfWisdom {
            source_card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mode: EffectMode::Basic,
            phase: BookOfWisdomPhase::SelectCard,
            thrown_card_color: None,
            available_offer_cards: Default::default(),
        },
    ));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveBookOfWisdom { selection_index: 0 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError(
            "ResolveBookOfWisdom: hand index is not an eligible card".to_string()
        )
    );

    // SelectFromOffer: out of range
    state.players[0].pending.active = Some(ActivePending::BookOfWisdom(
        mk_types::pending::PendingBookOfWisdom {
            source_card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mode: EffectMode::Basic,
            phase: BookOfWisdomPhase::SelectFromOffer,
            thrown_card_color: Some(BasicManaColor::Green),
            available_offer_cards: [CardId::from(CARD_REFRESHING_WALK)].into_iter().collect(),
        },
    ));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveBookOfWisdom { selection_index: 3 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError(
            "ResolveBookOfWisdom: offer selection index out of range".to_string()
        )
    );

    // SelectFromOffer: missing thrown card color when fallback lookup yields None
    state.players[0].pending.active = Some(ActivePending::BookOfWisdom(
        mk_types::pending::PendingBookOfWisdom {
            source_card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mode: EffectMode::Powered,
            phase: BookOfWisdomPhase::SelectFromOffer,
            thrown_card_color: None,
            available_offer_cards: [CardId::from(CARD_WOUND)].into_iter().collect(),
        },
    ));
    let before = serde_json::to_value(&state).unwrap();
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveBookOfWisdom { selection_index: 0 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError(
            "ResolveBookOfWisdom: missing thrown card color".to_string()
        )
    );
    assert_eq!(serde_json::to_value(&state).unwrap(), before);
}

#[test]
fn tome_of_all_spells_preserves_internal_error_messages_on_invalid_phase_and_index() {
    let mut state = setup_playing_game(vec![CARD_FIREBALL, CARD_MARCH]);
    let mut undo = UndoStack::new();

    // No active pending
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError(
            "ResolveTomeOfAllSpells: no active TomeOfAllSpells pending".to_string()
        )
    );

    // SelectCard: ineligible card (Spell)
    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(
        mk_types::pending::PendingTomeOfAllSpells {
            source_card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mode: EffectMode::Basic,
            phase: mk_types::pending::TomeOfAllSpellsPhase::SelectCard,
            discarded_color: None,
            available_spells: Vec::new(),
        },
    ));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError(
            "ResolveTomeOfAllSpells: hand index is not an eligible card".to_string()
        )
    );

    // SelectSpell: out of range
    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(
        mk_types::pending::PendingTomeOfAllSpells {
            source_card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mode: EffectMode::Basic,
            phase: mk_types::pending::TomeOfAllSpellsPhase::SelectSpell,
            discarded_color: Some(BasicManaColor::Red),
            available_spells: vec![CardId::from(CARD_FIREBALL)],
        },
    ));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTomeOfAllSpells { selection_index: 4 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError(
            "ResolveTomeOfAllSpells: spell selection_index out of range".to_string()
        )
    );
}

// =========================================================================
// Circlet of Proficiency (Powered) — issue #1648
// =========================================================================

const TEST_UNKNOWN_SKILL_ID: &str = "nonexistent_test_skill";

#[test]
fn circlet_powered_excludes_owned_skills_and_prevents_duplication() {
    let mut state = create_solo_game(42, Hero::Norowas);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills = vec![SkillId::from(SKILL_NOROWAS_DAY_SHARPSHOOTING)];
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: None }
                if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )
    });

    match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(pending)) => {
            assert_eq!(pending.mode, EffectMode::Powered);
            assert_eq!(
                pending.available_skills,
                vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS)],
                "Powered Circlet must only offer unowned skills from offers.common_skills"
            );
        }
        other => panic!("expected CircletOfProficiency pending, got {other:?}"),
    }

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .contains(&LegalAction::ResolveCircletOfProficiency { selection_index: 0 }));
    assert!(!legal
        .actions
        .contains(&LegalAction::ResolveCircletOfProficiency { selection_index: 1 }));
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCircletOfProficiency { selection_index: 1 },
            legal.epoch,
        )
        .is_err(),
        "out-of-range selection_index must fail"
    );

    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(
        state.players[0].skills,
        vec![
            SkillId::from(SKILL_NOROWAS_DAY_SHARPSHOOTING),
            SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        ]
    );
    assert!(state.offers.common_skills.is_empty());
    assert!(state.players[0]
        .removed_cards
        .contains(&CardId::from(CARD_CIRCLET_OF_PROFICIENCY)));
    assert!(result.events.iter().any(|e| matches!(
        e,
        GameEvent::SkillGained { player_id, skill_id }
            if *player_id == state.players[0].id
                && skill_id.as_str() == SKILL_ARYTHEA_DARK_PATHS
    )));

    let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let dark_paths_count = post_legal
        .actions
        .iter()
        .filter(|a| {
            matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_DARK_PATHS)
        })
        .count();
    let sharpshooting_count = post_legal
        .actions
        .iter()
        .filter(|a| {
            matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_DAY_SHARPSHOOTING)
        })
        .count();
    assert_eq!(dark_paths_count, 1);
    assert!(sharpshooting_count <= 1);
    assert!(
        undo.can_undo(),
        "deterministic Powered Circlet acquisition must remain undoable"
    );
}

#[test]
fn circlet_powered_allows_own_hero_unchosen_skill_from_common_offer() {
    let mut state = create_solo_game(42, Hero::Norowas);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills = vec![SkillId::from(SKILL_NOROWAS_DAY_SHARPSHOOTING)];
    state.offers.common_skills = vec![
        SkillId::from(SKILL_NOROWAS_FORWARD_MARCH),
        SkillId::from(SKILL_NOROWAS_FORWARD_MARCH),
    ];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: None }
                if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )
    });
    match &state.players[0].pending.active {
        Some(ActivePending::CircletOfProficiency(pending)) => {
            assert_eq!(
                pending.available_skills,
                vec![SkillId::from(SKILL_NOROWAS_FORWARD_MARCH)]
            );
        }
        other => panic!("expected CircletOfProficiency pending, got {other:?}"),
    }

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveCircletOfProficiency { selection_index: 0 })
    });
    assert_eq!(
        state.players[0].skills,
        vec![
            SkillId::from(SKILL_NOROWAS_DAY_SHARPSHOOTING),
            SkillId::from(SKILL_NOROWAS_FORWARD_MARCH),
        ]
    );
    assert_eq!(
        state.offers.common_skills,
        vec![SkillId::from(SKILL_NOROWAS_FORWARD_MARCH)],
        "resolving once removes only one copy from offers.common_skills"
    );
    assert!(undo.can_undo());
}

#[test]
fn circlet_powered_acquires_passive_bonds_of_loyalty_with_side_effects_and_checkpoint() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

    let slots_before = crate::commerce::player_command_slots(&state.players[0]);
    let offer_units_before = state.offers.units.len();
    let deck_units_before = state.decks.unit_deck.len();
    assert!(
        deck_units_before >= 2,
        "solo setup must provide at least 2 regular units in unit_deck"
    );

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: None }
                if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )
    });
    assert!(undo.can_undo());

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveCircletOfProficiency { selection_index: 0 })
    });

    assert!(state.players[0]
        .skills
        .contains(&SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY)));
    assert!(state.offers.common_skills.is_empty());
    assert_eq!(state.offers.units.len(), offer_units_before + 2);
    assert_eq!(state.decks.unit_deck.len(), deck_units_before - 2);
    assert_eq!(
        crate::commerce::player_command_slots(&state.players[0]),
        slots_before + 1
    );
    assert!(
        !undo.can_undo(),
        "acquiring Bonds of Loyalty draws hidden units and must set an undo checkpoint"
    );

    let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!post_legal.actions.iter().any(|a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_BONDS_OF_LOYALTY)
    }));
}

#[test]
fn circlet_powered_acquires_mana_enhancement_and_triggers_on_powered_card() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.source.dice.clear();
    state.players[0].skills.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)];
    state.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_MARCH),
    ];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: None }
                if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveCircletOfProficiency { selection_index: 0 })
    });
    assert!(state.players[0]
        .skills
        .contains(&SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)));
    assert!(state.offers.common_skills.is_empty());

    // Playing powered March with Green mana must trigger Mana Enhancement:
    // +1 Green crystal and token placed in interactive_skill_center.
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { card_id, mana_color: Some(BasicManaColor::Green), .. }
                if card_id.as_str() == CARD_MARCH
        )
    });
    assert_eq!(state.players[0].crystals.green, 1);
    assert!(state.interactive_skill_center.iter().any(|entry| {
        entry.skill_id.as_str() == SKILL_KRANG_MANA_ENHANCEMENT
            && matches!(
                entry.payload,
                InteractiveSkillPayload::ManaEnhancement {
                    marked_color: BasicManaColor::Green
                }
            )
    }));
}

#[test]
fn circlet_powered_acquires_active_interactive_skill_and_makes_it_usable() {
    let mut state = create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].skills.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER)];
    state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: None }
                if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveCircletOfProficiency { selection_index: 0 })
    });

    assert!(state.players[0]
        .skills
        .contains(&SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER)));
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER
        )
    });
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|entry| entry.skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER));
}

#[test]
fn circlet_powered_playability_gated_when_common_skills_empty_or_all_owned() {
    let undo = UndoStack::new();

    for (owned, offer) in [
        (vec![SKILL_ARYTHEA_DARK_PATHS], vec![]),
        (vec![SKILL_ARYTHEA_DARK_PATHS], vec![SKILL_ARYTHEA_DARK_PATHS]),
        (vec![], vec![TEST_UNKNOWN_SKILL_ID]),
    ] {
        let mut state = create_solo_game(42, Hero::Norowas);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.players[0].skills = owned.into_iter().map(SkillId::from).collect();
        state.offers.common_skills = offer.into_iter().map(SkillId::from).collect();
        state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. }
                    if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
            )),
            "PlayCardPowered must not be enumerated when no unowned skill exists in offers.common_skills"
        );
        assert!(
            legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardSideways { card_id, .. }
                    if card_id.as_str() == CARD_CIRCLET_OF_PROFICIENCY
            )),
            "PlayCardSideways must remain enumerated when Powered Circlet is unplayable"
        );
    }
}

#[test]
fn circlet_powered_resolve_fails_closed_when_owned_missing_or_unknown() {
    use mk_types::pending::PendingCircletOfProficiency;

    let cases: [(&str, Vec<&str>, Vec<&str>, &str); 3] = [
        (
            "already owned even if present in offer",
            vec![SKILL_ARYTHEA_DARK_PATHS],
            vec![SKILL_ARYTHEA_DARK_PATHS],
            SKILL_ARYTHEA_DARK_PATHS,
        ),
        (
            "missing from offers.common_skills",
            vec![],
            vec![SKILL_NOROWAS_FORWARD_MARCH],
            SKILL_ARYTHEA_DARK_PATHS,
        ),
        (
            "unknown skill id even if present in offer",
            vec![],
            vec![TEST_UNKNOWN_SKILL_ID],
            TEST_UNKNOWN_SKILL_ID,
        ),
    ];

    for (label, owned, offer, chosen) in cases {
        let mut state = create_solo_game(42, Hero::Norowas);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.players[0].skills = owned.into_iter().map(SkillId::from).collect();
        state.offers.common_skills = offer.into_iter().map(SkillId::from).collect();
        state.players[0].pending.active = Some(ActivePending::CircletOfProficiency(
            PendingCircletOfProficiency {
                mode: EffectMode::Powered,
                available_skills: vec![SkillId::from(chosen)],
            },
        ));

        let state_before = serde_json::to_value(&state).unwrap();

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let result = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
            epoch,
        );
        assert!(result.is_err(), "case '{label}' must fail closed");
        assert!(
            matches!(
                &state.players[0].pending.active,
                Some(ActivePending::CircletOfProficiency(p))
                    if p.mode == EffectMode::Powered
                        && p.available_skills == vec![SkillId::from(chosen)]
            ),
            "case '{label}' must restore pending.active"
        );
        assert_eq!(
            serde_json::to_value(&state).unwrap(),
            state_before,
            "case '{label}' must leave GameState completely unchanged"
        );
    }
}

#[test]
fn mysterious_box_circlet_powered_resumes_fame_continuation_and_skips_when_empty() {
    // 1. Non-empty offer: pauses on CircletOfProficiency Powered, acquires skill, then resumes +1 Fame.
    {
        let mut state = create_solo_game(42, Hero::Norowas);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.players[0].skills.clear();
        state.offers.artifacts.clear();
        state.decks.artifact_deck = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
        state.decks.artifact_deck_initialized = true;
        state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS)];
        state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
        let fame_before = state.players[0].fame;

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardBasic { hand_index: 0, card_id }
                    if card_id.as_str() == CARD_MYSTERIOUS_BOX
            )
        });
        // Option 1 = revealed artifact (Circlet) Powered + Fame +1 continuation.
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::ResolveChoice { choice_index: 1 })
        });
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CircletOfProficiency(ref p)) if p.mode == EffectMode::Powered
        ));
        assert_eq!(
            state.players[0].fame, fame_before,
            "MysteriousBox +1 Fame must wait until Powered Circlet resolves"
        );

        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::ResolveCircletOfProficiency { selection_index: 0 })
        });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(
            state.players[0].skills,
            vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS)]
        );
        assert!(state.offers.common_skills.is_empty());
        assert_eq!(state.players[0].fame, fame_before + 1);
    }

    // 2. Empty offer: skips cleanly without leaving an empty PendingCircletOfProficiency.
    {
        let mut state = create_solo_game(42, Hero::Norowas);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.players[0].skills = vec![SkillId::from(SKILL_NOROWAS_DAY_SHARPSHOOTING)];
        state.offers.artifacts.clear();
        state.decks.artifact_deck = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
        state.decks.artifact_deck_initialized = true;
        state.offers.common_skills.clear();
        state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
        let fame_before = state.players[0].fame;

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::PlayCardBasic { hand_index: 0, card_id }
                    if card_id.as_str() == CARD_MYSTERIOUS_BOX
            )
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::ResolveChoice { choice_index: 1 })
        });

        assert!(
            state.players[0].pending.active.is_none(),
            "MysteriousBox + Powered Circlet with empty offer must not leave an empty pending"
        );
        assert_eq!(
            state.players[0].skills,
            vec![SkillId::from(SKILL_NOROWAS_DAY_SHARPSHOOTING)]
        );
        assert_eq!(state.players[0].fame, fame_before + 1);
    }
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "on_skill_acquired")]
fn on_skill_acquired_panics_in_debug_on_duplicate_ownership() {
    let mut state = create_solo_game(42, Hero::Norowas);
    let owned = SkillId::from(SKILL_NOROWAS_DAY_SHARPSHOOTING);
    state.players[0].skills = vec![owned.clone()];
    on_skill_acquired(&mut state, 0, &owned, None);
}

#[test]
fn sword_basic_multi_card_non_wound_discard_and_zero_confirm() {
    use mk_types::modifier::ModifierEffect;

    // 1. Discard 3 non-Wound cards [Spell, Artifact, BasicAction], excluding Wound.
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].hand = vec![
            CardId::from(CARD_SWORD_OF_JUSTICE),
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_BOOK_OF_WISDOM),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];

        let mut undo = UndoStack::new();
        play_sword_of_justice(&mut state, &mut undo, EffectMode::Basic);

        let ss = match &state.players[0].pending.active {
            Some(ActivePending::SubsetSelection(ss)) => ss,
            other => panic!("Expected SubsetSelection for Sword of Justice basic, got {other:?}"),
        };
        assert_eq!(ss.pool_size, 3);
        assert_eq!(ss.min_selections, 0);
        assert_eq!(ss.max_selections, 3);

        // Select all 3 eligible cards (pool indices 0, 1, 2; Wound at hand index 3 is excluded).
        // Selecting the 3rd auto-confirms.
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 0 }));
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 1 }));
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 2 }));

        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 9);
        assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 9);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
        assert_eq!(state.players[0].discard.len(), 3);
        assert!(state.players[0].flags.contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
        assert!(state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            ModifierEffect::FamePerEnemyDefeated { fame_per_enemy: 1, .. }
        )));
    }

    // 2. Confirm 0 cards: 0 attack, nothing discarded, FamePerEnemyDefeated still installed.
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].hand = vec![
            CardId::from(CARD_SWORD_OF_JUSTICE),
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_WOUND),
        ];

        let mut undo = UndoStack::new();
        play_sword_of_justice(&mut state, &mut undo, EffectMode::Basic);
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetConfirm));

        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_WOUND)]);
        assert!(state.players[0].discard.is_empty());
        assert!(!state.players[0].flags.contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
        assert!(state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            ModifierEffect::FamePerEnemyDefeated { fame_per_enemy: 1, .. }
        )));
    }

    // 3. Single eligible card auto-confirm is reversible via Undo.
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].hand = vec![
            CardId::from(CARD_SWORD_OF_JUSTICE),
            CardId::from(CARD_MARCH),
        ];

        let mut undo = UndoStack::new();
        play_sword_of_justice(&mut state, &mut undo, EffectMode::Basic);
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 0 }));
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
        assert!(state.players[0].discard.contains(&CardId::from(CARD_MARCH)));

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::SubsetSelection(_))
        ));
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
        assert!(state.players[0].hand.contains(&CardId::from(CARD_MARCH)));
    }
}

fn play_bow_of_starsdawn(state: &mut GameState, undo: &mut UndoStack, mode: EffectMode) {
    apply_enumerated(state, undo, |action| match mode {
        EffectMode::Basic => matches!(
            action,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_BOW_OF_STARSDAWN
        ),
        EffectMode::Powered => matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_BOW_OF_STARSDAWN
        ),
    });
}

#[test]
fn bow_basic_in_attack_phase_awards_fame_without_double_count() {
    use mk_types::modifier::ModifierEffect;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_THUGS_GRAY]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].fame = 0;
    state.players[0].hand = vec![
        CardId::from(CARD_BOW_OF_STARSDAWN),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_BOOK_OF_WISDOM),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
    ];

    let mut undo = UndoStack::new();
    play_bow_of_starsdawn(&mut state, &mut undo, EffectMode::Basic);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 0 }));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 1 }));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetConfirm));

    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.physical, 4);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::BowPhaseFameTracking { fame_per_enemy: 1 }
    )));

    // Defeat both enemies in Attack phase via Melee attack pool (execute_attack declares Melee).
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 2);
    let base_fame = state.players[0].fame;
    assert_eq!(state.combat.as_ref().unwrap().phase_defeats, 2);

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());
    let expected_total = base_fame + 2;
    assert_eq!(state.players[0].fame, expected_total);
    assert_eq!(
        state.completed_combat.as_ref().unwrap().fame_gained,
        expected_total as u32,
        "completed_combat must report exact fame without double counting"
    );
    let combat_ended_fame = res.events.iter().find_map(|e| match e {
        GameEvent::CombatEnded { total_fame_gained, .. } => *total_fame_gained,
        _ => None,
    });
    assert_eq!(combat_ended_fame, Some(expected_total as u32));
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::BowPhaseFameTracking { .. }
    )));
}

#[test]
fn bow_basic_and_bow_powered_combined_attack_triggers_single_choice() {
    use mk_types::modifier::ModifierEffect;

    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].hand = vec![
        CardId::from(CARD_BOW_OF_STARSDAWN),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_BOOK_OF_WISDOM),
        CardId::from(CARD_MARCH),
    ];
    let mut undo = UndoStack::new();
    // Install BowAttackTransformation directly (powered Bow effect).
    mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("bow_powered_test"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_BOW_OF_STARSDAWN),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: ModifierEffect::BowAttackTransformation,
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    }
    .tap_push(&mut state.active_modifiers);

    play_bow_of_starsdawn(&mut state, &mut undo, EffectMode::Basic);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 0 }));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 1 }));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 2 }));

    // ONE BowAttackTransformation Choice (Ranged 12 vs Siege 6), NOT 3 separate prompts.
    let options = match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => &c.options,
        other => panic!("Expected single BowAttackTransformation Choice, got {other:?}"),
    };
    assert_eq!(options.len(), 2);
    assert!(matches!(
        options[0],
        CardEffect::GainAttackBowResolved { amount: 12, combat_type: CombatType::Ranged, .. }
    ));
    assert!(matches!(
        options[1],
        CardEffect::GainAttackBowResolved { amount: 6, combat_type: CombatType::Siege, .. }
    ));

    // Choosing Ranged 12 resolves the attack AND runs BowPhaseFameTracking continuation.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::ResolveChoice { choice_index: 0 }));
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 12);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::BowPhaseFameTracking { fame_per_enemy: 1 }
    )));
}

trait TapPush: Sized {
    fn tap_push(self, vec: &mut Vec<Self>) {
        vec.push(self);
    }
}
impl<T> TapPush for T {}

#[test]
fn bow_basic_retroactive_same_phase_defeat_ignores_prior_phase() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_THUGS_GRAY, ENEMY_DIGGERS]);
    state.players[0].fame = 0;
    state.players[0].hand = vec![CardId::from(CARD_BOW_OF_STARSDAWN)];
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;

    let mut undo = UndoStack::new();
    // Defeat enemy 0 (Prowlers) in RangedSiege.
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    assert_eq!(state.combat.as_ref().unwrap().phase_defeats, 1);

    // Advance RangedSiege -> Block (block Thugs & Diggers to avoid Brutal knockout) -> AssignDamage -> Attack.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    assert_eq!(state.combat.as_ref().unwrap().phase_defeats, 0);
    state.players[0].combat_accumulator.block_elements.physical = 5;
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 } if enemy_instance_id.as_str() == TEST_ENEMY_1)
    });
    // Leftover block points from a prior DeclareBlock are not carried over.
    state.players[0].combat_accumulator.block_elements.physical = 5;
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::DeclareBlock { enemy_instance_id, attack_index: 0 } if enemy_instance_id.as_str() == TEST_ENEMY_2)
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Defeat enemy 1 (Thugs) in Attack BEFORE playing Bow Basic.
    state.players[0].combat_accumulator.attack.normal = 5;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 5;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    assert_eq!(state.combat.as_ref().unwrap().phase_defeats, 1);

    // Play Bow Basic with 0 other cards left: skips SubsetSelection, installs tracker.
    play_bow_of_starsdawn(&mut state, &mut undo, EffectMode::Basic);
    assert!(state.players[0].pending.active.is_none());
    let fame_before_exit = state.players[0].fame;

    // Exit Attack phase: awards +1 for Thugs ONLY (not Prowlers from RangedSiege).
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    assert_eq!(state.players[0].fame, fame_before_exit + 1);
}

#[test]
fn bow_basic_in_ranged_siege_expires_before_attack_phase() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS, ENEMY_THUGS_GRAY]);
    state.players[0].fame = 0;
    state.players[0].hand = vec![
        CardId::from(CARD_BOW_OF_STARSDAWN),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_FIREBALL),
    ];

    let mut undo = UndoStack::new();
    play_bow_of_starsdawn(&mut state, &mut undo, EffectMode::Basic);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 0 }));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::SubsetSelect { index: 1 }));

    // Defeat Prowlers (armor 3) with Bow's Ranged 4.
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    let fame_before_rs_exit = state.players[0].fame;

    // RangedSiege -> Block pays +1 and expires BowPhaseFameTracking.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    assert_eq!(state.players[0].fame, fame_before_rs_exit + 1);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. }
    )));

    // Block -> AssignDamage -> Attack, defeat Thugs in Attack, exit combat: NO bonus Bow fame.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    execute_attack(&mut state, &mut undo, CombatType::Melee, 1);
    let fame_before_attack_exit = state.players[0].fame;
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    assert_eq!(state.players[0].fame, fame_before_attack_exit);
}

#[test]
fn bow_powered_transforms_ranged_and_siege_units_in_attack_phase_and_coordinated_fire() {
    use mk_data::units::{UNIT_CATAPULTS, UNIT_SHOCKTROOPS, UNIT_UTEM_CROSSBOWMEN};

    for (unit_id, ability_index, opt0_expected, opt1_expected, expects_unit_bonus) in [
        (
            UNIT_UTEM_CROSSBOWMEN,
            2usize,
            (4u32, CombatType::Ranged),
            (2u32, CombatType::Siege),
            false,
        ),
        (
            UNIT_CATAPULTS,
            0usize,
            (3u32, CombatType::Siege),
            (6u32, CombatType::Ranged),
            false,
        ),
        (
            UNIT_SHOCKTROOPS,
            0usize,
            (2u32, CombatType::Ranged),
            (1u32, CombatType::Siege),
            true,
        ),
    ] {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].hand = vec![CardId::from(CARD_BOW_OF_STARSDAWN)];
        state.players[0].units.push(make_unit("u_test", unit_id, 2, false));

        let mut undo = UndoStack::new();
        play_bow_of_starsdawn(&mut state, &mut undo, EffectMode::Powered);

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ActivateUnit { ability_index: idx, .. } if *idx == ability_index)
        });

        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert_eq!(choice.options.len(), 2);
                assert!(matches!(
                    choice.options[0],
                    CardEffect::GainAttackBowResolved { amount, combat_type, .. }
                        if amount == opt0_expected.0 && combat_type == opt0_expected.1
                ));
                assert!(matches!(
                    choice.options[1],
                    CardEffect::GainAttackBowResolved { amount, combat_type, .. }
                        if amount == opt1_expected.0 && combat_type == opt1_expected.1
                ));
            }
            other => panic!("Expected Bow choice for {unit_id}, got {other:?}"),
        }

        if expects_unit_bonus {
            assert!(
                state.active_modifiers.iter().any(|m| matches!(
                    &m.effect,
                    mk_types::modifier::ModifierEffect::UnitAttackBonus {
                        amount: 1,
                        exclude_unit_instance_id: Some(uid),
                    } if uid.as_str() == "u_test"
                )),
                "CoordinatedFire must still apply UnitAttackBonus for other units"
            );
        }

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveChoice { choice_index: 1 })
        });
        assert!(state.players[0].pending.active.is_none());
        let atk = &state.players[0].combat_accumulator.attack;
        match opt1_expected.1 {
            CombatType::Siege => assert_eq!(atk.siege, opt1_expected.0),
            CombatType::Ranged => assert_eq!(atk.ranged, opt1_expected.0),
            CombatType::Melee => unreachable!(),
        }
    }
}

#[test]
fn bow_powered_fortified_keep_enumerates_ranged_unit_and_filters_bow_choice_to_siege() {
    use mk_data::units::{UNIT_CATAPULTS, UNIT_UTEM_CROSSBOWMEN};

    for (unit_id, ability_index, expected_siege_idx, expected_siege_amount) in [
        // Ranged 2 input -> [Ranged 4 (filtered), Siege 2 (kept at index 1)]
        (UNIT_UTEM_CROSSBOWMEN, 2usize, 1usize, 2u32),
        // Siege 3 input -> [Siege 3 (kept at index 0), Ranged 6 (filtered)]
        (UNIT_CATAPULTS, 0usize, 0usize, 3u32),
    ] {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().is_at_fortified_site = true;
        state.players[0].hand = vec![CardId::from(CARD_BOW_OF_STARSDAWN)];
        state.players[0].units.push(make_unit("u_fort", unit_id, 2, false));

        let mut undo = UndoStack::new();
        play_bow_of_starsdawn(&mut state, &mut undo, EffectMode::Powered);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::ActivateUnit { ability_index: idx, .. } if *idx == ability_index
            )),
            "{unit_id} ability {ability_index} must be enumerated at fortified Keep with Bow Powered"
        );

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ActivateUnit { ability_index: idx, .. } if *idx == ability_index)
        });

        let choice_indices: Vec<usize> = enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .into_iter()
            .filter_map(|a| match a {
                LegalAction::ResolveChoice { choice_index } => Some(choice_index),
                _ => None,
            })
            .collect();
        assert_eq!(
            choice_indices,
            vec![expected_siege_idx],
            "{unit_id} Bow choice at fortified Keep must only offer Siege option"
        );

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveChoice { choice_index } if *choice_index == expected_siege_idx)
        });
        assert_eq!(
            state.players[0].combat_accumulator.attack.siege,
            expected_siege_amount
        );
    }
}

#[test]
fn bow_and_sword_powered_stack_in_attack_phase_and_persist_across_second_combat() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]); // armor 3
    state.players[0].hand = vec![
        CardId::from(CARD_BOW_OF_STARSDAWN),
        CardId::from(CARD_SWORD_OF_JUSTICE),
    ];

    let mut undo = UndoStack::new();
    play_bow_of_starsdawn(&mut state, &mut undo, EffectMode::Powered);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWORD_OF_JUSTICE));

    // Confirm Siege 4 Physical -> Ranged 8 Physical via Bow stays 8 in RangedSiege (not doubled by Sword).
    let mut queue = crate::effect_queue::EffectQueue::new();
    queue.push(
        CardEffect::GainAttack {
            amount: 4,
            combat_type: CombatType::Siege,
            element: Element::Physical,
        },
        None,
    );
    match queue.drain(&mut state, 0) {
        crate::effect_queue::DrainResult::NeedsChoice { options, continuation, resolution } => {
            assert!(continuation.is_empty());
            state.players[0].pending.active = Some(ActivePending::Choice(
                mk_types::pending::PendingChoice {
                    card_id: None,
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: Vec::new(),
                    movement_bonus_applied: false,
                    resolution,
                },
            ));
        }
        other => panic!("Expected Bow choice for Siege 4 Physical, got {other:?}"),
    }
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveChoice { choice_index: 1 })
    });
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 8);
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged_elements.physical,
        8
    );
    let enemy_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let rs_eval = crate::combat_resolution::evaluate_attack(
        &state,
        &state.players[0],
        std::slice::from_ref(&enemy_id),
        CombatType::Ranged,
    )
    .unwrap();
    assert_eq!(rs_eval.result.effective_attack, 8);

    // In Attack phase, Ranged 8 Physical is doubled by Sword Powered to 16 effective Physical.
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let atk_eval = crate::combat_resolution::evaluate_attack(
        &state,
        &state.players[0],
        std::slice::from_ref(&enemy_id),
        CombatType::Ranged,
    )
    .unwrap();
    assert_eq!(atk_eval.result.effective_attack, 16);

    // End combat #1 and start combat #2 on the same turn: Bow & Sword modifiers persist.
    crate::modifiers::expire_modifiers_combat(&mut state.active_modifiers);
    state.combat = None;
    let tokens = [mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();

    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        mk_types::modifier::ModifierEffect::BowAttackTransformation
    )));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        mk_types::modifier::ModifierEffect::DoublePhysicalAttacks
    )));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        mk_types::modifier::ModifierEffect::RemovePhysicalResistance
    )));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        mk_types::modifier::ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy: 1,
            exclude_summoned: true,
        }
    )));
}

#[test]
fn convert_move_to_attack_ranged_triggers_bow_powered_choice() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].move_points = 3;
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("mod_move_to_ranged"),
        source: mk_types::modifier::ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_NOROWAS_FORWARD_MARCH),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::MoveToAttackConversion {
            cost_per_point: 1,
            attack_type: mk_types::modifier::CombatValueType::Ranged,
        },
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("mod_bow_conv"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_BOW_OF_STARSDAWN),
            player_id: pid.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::BowAttackTransformation,
        created_at_round: 1,
        created_by_player_id: pid,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| matches!(
        a,
        LegalAction::ConvertMoveToAttack {
            move_points: 3,
            attack_type: mk_types::modifier::CombatValueType::Ranged,
        }
    ));

    match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 2);
            assert!(matches!(
                choice.options[0],
                CardEffect::GainAttackBowResolved {
                    amount: 6,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                }
            ));
            assert!(matches!(
                choice.options[1],
                CardEffect::GainAttackBowResolved {
                    amount: 3,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                }
            ));
        }
        other => panic!("Expected Bow choice for ConvertMoveToAttack Ranged, got {other:?}"),
    }
    apply_enumerated(&mut state, &mut undo, |a| matches!(
        a,
        LegalAction::ResolveChoice { choice_index: 1 }
    ));
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 3);
}

fn setup_tovak_solo_conquest_level2_with_box() -> GameState {
    let mut cfg = mk_data::scenarios::solo_conquest();
    cfg.starting_level = 2;
    let mut state = crate::setup::create_solo_game_with_scenario(
        103,
        Hero::Tovak,
        cfg,
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    crate::setup::place_initial_tiles(&mut state);
    // Dismiss the promoted starting level-2 reward so PlayerTurns exposes card play.
    state.players[0].pending.active = None;
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_MARCH)];
    state.offers.artifacts.clear();
    state
}

#[test]
fn mysterious_box_reveals_from_artifact_deck_checkpoints_undo_and_returns_to_bottom() {
    let mut state = setup_tovak_solo_conquest_level2_with_box();
    state.decks.artifact_deck = vec![
        CardId::from(CARD_DRUIDIC_STAFF),
        CardId::from(CARD_BOOK_OF_WISDOM),
    ];
    state.decks.artifact_deck_initialized = true;
    let rng_before = state.rng;
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(state.rng, rng_before, "legality check must not mutate RNG");
    assert!(legal.actions.iter().any(|action| matches!(
        action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id }
            if card_id.as_str() == CARD_MYSTERIOUS_BOX
    )));

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardBasic { hand_index: 0, card_id }
                if card_id.as_str() == CARD_MYSTERIOUS_BOX
        )
    });

    let box_state = state.players[0]
        .mysterious_box_state
        .as_ref()
        .expect("Mysterious Box must record revealed artifact");
    assert_eq!(box_state.revealed_artifact_id.as_str(), CARD_DRUIDIC_STAFF);
    assert!(state.offers.artifacts.is_empty());
    assert_eq!(state.decks.artifact_deck, vec![CardId::from(CARD_BOOK_OF_WISDOM)]);
    assert!(!undo.can_undo(), "Mysterious Box reveal must checkpoint undo");

    // Skip using the revealed artifact, play another card to satisfy §5a, and end the turn.
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveChoice { choice_index: 2 })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndTurn)
    });
    // Calling cleanup again must be a no-op so the artifact is returned exactly once.
    crate::end_turn::apply_mysterious_box_cleanup(&mut state, 0);

    assert!(state.players[0].mysterious_box_state.is_none());
    assert_eq!(
        state.decks.artifact_deck,
        vec![
            CardId::from(CARD_BOOK_OF_WISDOM),
            CardId::from(CARD_DRUIDIC_STAFF),
        ]
    );
}

#[test]
fn mysterious_box_lazy_inits_uninitialized_artifact_deck_without_perturbing_legality_rng() {
    let mut state = setup_tovak_solo_conquest_level2_with_box();
    state.decks.artifact_deck.clear();
    state.decks.artifact_deck_initialized = false;
    let rng_before = state.rng;
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|action| matches!(
        action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id }
            if card_id.as_str() == CARD_MYSTERIOUS_BOX
    )));
    assert_eq!(state.rng, rng_before, "read-only legality check must not mutate RNG");
    assert!(
        !state.decks.artifact_deck_initialized && state.decks.artifact_deck.is_empty(),
        "read-only legality check must not initialize artifact_deck"
    );

    let mut expected_rng = rng_before;
    let mut expected_deck: Vec<CardId> = mk_data::cards::ARTIFACT_IDS
        .iter()
        .copied()
        .map(CardId::from)
        .collect();
    expected_rng.shuffle(&mut expected_deck);
    let expected_top = expected_deck[0].clone();

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardBasic { hand_index: 0, card_id }
                if card_id.as_str() == CARD_MYSTERIOUS_BOX
        )
    });

    assert!(state.decks.artifact_deck_initialized);
    assert_eq!(state.rng, expected_rng);
    assert_eq!(
        state.players[0]
            .mysterious_box_state
            .as_ref()
            .unwrap()
            .revealed_artifact_id,
        expected_top
    );
    assert_eq!(state.decks.artifact_deck, expected_deck[1..]);
    assert!(!undo.can_undo(), "lazy init reveal must checkpoint undo");

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveChoice { choice_index: 2 })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH
        )
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndTurn)
    });

    assert_eq!(state.decks.artifact_deck.len(), expected_deck.len());
    assert_eq!(state.decks.artifact_deck.last(), Some(&expected_top));
}

#[test]
fn mysterious_box_disallowed_when_artifact_deck_exhausted() {
    let mut state = setup_tovak_solo_conquest_level2_with_box();
    state.decks.artifact_deck.clear();
    state.decks.artifact_deck_initialized = true;
    // Populate offers.artifacts to prove Mysterious Box ignores it entirely.
    state.offers.artifacts = vec![CardId::from(CARD_BOOK_OF_WISDOM)];
    let rng_before = state.rng;
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.iter().any(|action| matches!(
        action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id }
            if card_id.as_str() == CARD_MYSTERIOUS_BOX
    )));
    let epoch = state.action_epoch;
    let res = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
        epoch,
    );
    assert!(matches!(res, Err(CheckedApplyError::ActionNotLegal)));
    assert_eq!(state.rng, rng_before);
    assert_eq!(state.offers.artifacts, vec![CardId::from(CARD_BOOK_OF_WISDOM)]);

    let mut queue = crate::effect_queue::EffectQueue::new();
    queue.push(CardEffect::MysteriousBox, None);
    let drain = queue.drain(&mut state, 0);
    assert!(matches!(drain, crate::effect_queue::DrainResult::Complete));
    assert!(state.players[0].mysterious_box_state.is_none());
    assert_eq!(state.rng, rng_before);
    assert_eq!(state.offers.artifacts, vec![CardId::from(CARD_BOOK_OF_WISDOM)]);
}

