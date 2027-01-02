use super::*;
use mk_data::cards::{
    CARD_AMULET_OF_THE_SUN, CARD_ARYTHEA_BATTLE_VERSATILITY, CARD_BANNER_OF_COURAGE,
    CARD_BANNER_OF_FORTITUDE, CARD_CHARM, CARD_CHILL,
    CARD_CHILLING_STARE, CARD_CONCENTRATION, CARD_CURE, CARD_DETERMINATION, CARD_DIPLOMACY,
    CARD_ENDLESS_GEM_POUCH, CARD_ENERGY_FLOW, CARD_EXPOSE, CARD_FORCE_OF_NATURE,
    CARD_GOLDYX_CRYSTAL_JOY, CARD_GOLDYX_WILL_FOCUS, CARD_HORN_OF_WRATH, CARD_IMPROVISATION,
    CARD_MAGIC_TALENT, CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_PROMISE, CARD_RAGE,
    CARD_RESTORATION, CARD_RUSH_OF_ADRENALINE, CARD_SHIELD_BASH, CARD_SPACE_BENDING, CARD_STAMINA,
    CARD_SWIFTNESS, CARD_SWORD_OF_JUSTICE, CARD_TRANQUILITY, CARD_TREMOR, CARD_WHIRLWIND,
    CARD_WINGS_OF_WIND, CARD_WOLFHAWK_SWIFT_REFLEXES, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_BLOOD_DEMON, ENEMY_DIGGERS, ENEMY_EARTH_ELEMENTAL, ENEMY_GRIM_LEGIONNARIES,
    ENEMY_ICE_MAGES, ENEMY_PROWLERS, ENEMY_SHADOW, ENEMY_ZOMBIE_HORDE,
};

// =========================================================================
// Normal turn: cards
// =========================================================================

fn give_strong_spell_mana(state: &mut GameState, color: ManaColor) {
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    for color in [color, ManaColor::Black] {
        state.players[0].pure_mana.push(ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }
}

#[test]
fn basic_spell_requires_mana_of_its_color() {
    let mut state = setup_game(vec![CARD_RESTORATION, mk_data::cards::CARD_WOUND]);
    state.source.dice.clear();

    let legal = enumerate_legal_actions(&state, 0);

    assert!(!legal.actions.iter().any(|action| matches!(
        action,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RESTORATION
    )));
}

#[test]
fn march_basic_and_sideways_no_powered() {
    // No tokens, crystals, or source dice — powered should NOT be emitted
    let mut state = setup_game(vec![CARD_MARCH]);
    state.source.dice.clear();

    // Not interacting: only move sideways (influence gated)
    let legal = enumerate_legal_actions(&state, 0);

    let basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    let powered = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH));
    let sideways_move = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Move, card_id, .. } if card_id.as_str() == CARD_MARCH));
    let sideways_inf = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Influence, card_id, .. } if card_id.as_str() == CARD_MARCH));

    assert!(basic, "march basic should be available");
    assert!(!powered, "march powered should NOT be available (no green mana)");
    assert!(sideways_move, "march sideways move should be available");
    assert!(!sideways_inf, "march sideways influence should NOT be available (not interacting)");

    // Interacting: only influence sideways (move gated)
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let legal = enumerate_legal_actions(&state, 0);

    let sideways_move = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Move, card_id, .. } if card_id.as_str() == CARD_MARCH));
    let sideways_inf = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Influence, card_id, .. } if card_id.as_str() == CARD_MARCH));

    assert!(!sideways_move, "march sideways move should NOT be available (interacting)");
    assert!(sideways_inf, "march sideways influence should be available (interacting)");
}

#[test]
fn march_powered_available_with_green_mana() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions(&state, 0);

    let powered = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH));
    assert!(powered, "march powered should be available with green mana");
}

#[test]
fn march_powered_available_with_gold_mana() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions(&state, 0);

    let powered = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH));
    assert!(powered, "march powered should be available with gold mana");
}

#[test]
fn march_powered_available_with_green_crystal() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].crystals.green = 1;
    let legal = enumerate_legal_actions(&state, 0);

    let powered = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH));
    assert!(
        powered,
        "march powered should be available with green crystal"
    );
}

#[test]
fn rage_outside_combat_only_sideways() {
    let state = setup_game(vec![CARD_RAGE]);
    let legal = enumerate_legal_actions(&state, 0);

    let basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE),
    );
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE),
    );
    let sideways = legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_RAGE));

    assert!(
        !basic,
        "rage basic (GainAttack choice) not playable outside combat"
    );
    assert!(!powered, "rage powered not playable outside combat");
    assert!(sideways, "rage sideways should be available");
}

#[test]
fn shield_bash_outside_combat_not_playable() {
    // Shield Bash is combat-only — its basic (GainBlock) and powered (GainBlock + modifier)
    // should NOT appear as legal actions outside combat, even though the modifier sub-effect
    // passes is_resolvable.
    let mut state = setup_game(vec![CARD_SHIELD_BASH]);
    // Give player blue mana so powered would be affordable if not filtered.
    state.players[0].crystals.blue = 1;
    let legal = enumerate_legal_actions(&state, 0);

    let basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SHIELD_BASH),
    );
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SHIELD_BASH),
    );
    let sideways = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_SHIELD_BASH),
    );

    assert!(!basic, "shield_bash basic should not be playable outside combat");
    assert!(!powered, "shield_bash powered should not be playable outside combat");
    assert!(sideways, "shield_bash sideways should still be available");
}

#[test]
fn mixed_category_card_allowed_outside_combat() {
    // Cards with mixed categories (e.g., Movement + Combat) should NOT be filtered
    // outside combat — they have non-combat utility.
    let state = setup_game(vec![CARD_WOLFHAWK_SWIFT_REFLEXES]);
    let legal = enumerate_legal_actions(&state, 0);

    let basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_SWIFT_REFLEXES),
    );
    assert!(basic, "wolfhawk_swift_reflexes (Movement + Combat) basic should be playable outside combat");
}

#[test]
fn wound_not_sideways_playable() {
    let state = setup_game(vec![CARD_WOUND]);
    let legal = enumerate_legal_actions(&state, 0);

    let sideways = legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardSideways { .. }));
    assert!(!sideways, "wound should not be sideways-playable (value 0)");
}

#[test]
fn no_sideways_when_resting() {
    // Use concentration (Draw cards) — not move-only, so basic is still offered.
    let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_MARCH]);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let legal = enumerate_legal_actions(&state, 0);

    let has_sideways = legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardSideways { .. }));
    assert!(
        !has_sideways,
        "sideways should not be playable while resting"
    );

    // Basic plays are still allowed during rest (FAQ S3) — for non-move-only cards.
    let has_basic = legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION));
    assert!(has_basic, "concentration basic (Draw) should be allowed while resting");

    // Move-only cards should be pruned during rest.
    let march_basic = legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH));
    assert!(!march_basic, "march basic (Move 2) should be pruned while resting");
}

#[test]
fn concentration_powered_filtered_when_only_discard_target_unpayable() {
    let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_IMPROVISATION]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let concentration_powered = legal.actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::PlayCardPowered {
                card_id,
                ..
            } if card_id.as_str() == CARD_CONCENTRATION
        )
    });
    let concentration_basic = legal.actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::PlayCardBasic {
                card_id,
                ..
            } if card_id.as_str() == CARD_CONCENTRATION
        )
    });

    assert!(
            !concentration_powered,
            "concentration powered should be filtered when its only boost target has unpayable discard cost"
        );
    assert!(
        concentration_basic,
        "concentration should remain playable in basic mode"
    );
}

#[test]
fn concentration_powered_available_when_discard_target_is_payable() {
    let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_IMPROVISATION, CARD_MARCH]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let concentration_powered = legal.actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::PlayCardPowered {
                card_id,
                ..
            } if card_id.as_str() == CARD_CONCENTRATION
        )
    });

    assert!(
            concentration_powered,
            "concentration powered should be available when boosted discard-cost target remains payable"
        );
}

// =========================================================================
// Card-based SelectCombatEnemy effects
// =========================================================================

#[test]
fn whirlwind_basic_skip_attack_single_enemy() {
    // Whirlwind basic: select enemy → skip its attack. Single enemy = auto-resolve.
    let (mut state, mut undo) = setup_card_combat(CARD_WHIRLWIND, &[ENEMY_PROWLERS]);
    // Add white mana to power whirlwind (it's a white spell)
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND
    )).expect("whirlwind basic should be playable in combat");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Single enemy → auto-resolve, should have EnemySkipAttack modifier
    // Combat instance IDs are "enemy_0", "enemy_1", etc.
    let has_skip = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    assert!(has_skip, "whirlwind basic should skip prowlers attack");
    // No pending — auto-resolved
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn whirlwind_powered_defeats_single_enemy() {
    // Whirlwind powered: select enemy → defeat outright. Attack phase only.
    let (mut state, mut undo) = setup_card_combat(CARD_WHIRLWIND, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::White);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND
    )).expect("whirlwind powered should be playable");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Enemy should be defeated
    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_defeated, "whirlwind powered should defeat prowlers");
    // Fame should be earned
    assert!(state.players[0].fame > 0, "should earn fame for defeated enemy");
}

#[test]
fn whirlwind_powered_not_playable_in_ranged_siege_phase() {
    // Whirlwind powered says "Play this only in the Attack Phase of combat."
    // It should NOT be playable during RangedSiege phase.
    let (mut state, _undo) = setup_card_combat(CARD_WHIRLWIND, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::White);

    // Default combat phase is RangedSiege
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &_undo);
    let has_powered = legal.actions.iter().any(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND
    ));
    assert!(!has_powered, "whirlwind powered should NOT be playable in RangedSiege phase");

    // Basic whirlwind (skip attack) should still be playable in RangedSiege
    let has_basic = legal.actions.iter().any(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND
    ));
    assert!(has_basic, "whirlwind basic should be playable in RangedSiege phase");
}

#[test]
fn whirlwind_powered_playable_in_attack_phase() {
    // Whirlwind powered should be playable in the Attack phase.
    let (mut state, mut undo) = setup_card_combat(CARD_WHIRLWIND, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::White);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND
    )).expect("whirlwind powered should be playable in Attack phase");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_defeated, "whirlwind powered should defeat enemy in Attack phase");
}

#[test]
fn concentration_powered_filtered_in_ranged_siege_when_only_melee_targets() {
    // Concentration (powered) = CardBoost { bonus: 2 }. If the only boost target
    // in hand is Rage (pure melee attack), Concentration should be filtered out
    // in RangedSiege phase because melee attack is useless there.
    let (mut state, _undo) = setup_card_combat(CARD_CONCENTRATION, &[ENEMY_PROWLERS]);
    state.players[0].hand = vec![CardId::from(CARD_CONCENTRATION), CardId::from(CARD_RAGE)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &_undo);
    let has_concentration_powered = legal.actions.iter().any(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
    ));
    assert!(
        !has_concentration_powered,
        "concentration powered should NOT be offered in RangedSiege when only boost target is melee-only rage"
    );
}

#[test]
fn concentration_powered_available_in_ranged_siege_with_ranged_target() {
    // If hand has a card with a ranged attack powered effect (wolfhawk_swift_reflexes),
    // Concentration should still be offered in RangedSiege.
    let (mut state, _undo) = setup_card_combat(CARD_CONCENTRATION, &[ENEMY_PROWLERS]);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
    ];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &_undo);
    let has_concentration_powered = legal.actions.iter().any(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
    ));
    assert!(
        has_concentration_powered,
        "concentration powered should be available in RangedSiege when a boost target has ranged attack"
    );
}

#[test]
fn swift_reflexes_attack_phase_prunes_reduce_attack_option() {
    let (mut state, mut undo) = setup_card_combat(CARD_WOLFHAWK_SWIFT_REFLEXES, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
        },
        epoch,
    )
    .unwrap();

    // PendingChoice has [Ranged Attack 1 (idx 0), ReduceAttack -1 (idx 1)].
    // Attack phase must prune ReduceAttack (idx 1), leaving only idx 0.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_indices: Vec<usize> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(*choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(choice_indices, vec![0]);
}

#[test]
fn concentration_powered_available_in_attack_phase_with_melee_target() {
    // Melee attack targets should be valid in the Attack phase.
    let (mut state, _undo) = setup_card_combat(CARD_CONCENTRATION, &[ENEMY_PROWLERS]);
    state.players[0].hand = vec![CardId::from(CARD_CONCENTRATION), CardId::from(CARD_RAGE)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &_undo);
    let has_concentration_powered = legal.actions.iter().any(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
    ));
    assert!(
        has_concentration_powered,
        "concentration powered should be available in Attack phase with melee target"
    );
}

#[test]
fn goldyx_will_focus_powered_gated_on_playable_boost_target() {
    // Alone in hand (no boost target): Will Focus powered must NOT be offered.
    {
        let mut state = setup_game(vec![CARD_GOLDYX_WILL_FOCUS]);
        state.players[0].hero = Hero::Goldyx;
        state.source.dice.clear();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS
            )),
            "Will Focus powered must NOT be offered without a boostable Action card in hand"
        );
    }

    // In RangedSiege with only melee Rage: Will Focus powered must NOT be offered.
    {
        let (mut state, undo) = setup_card_combat(CARD_GOLDYX_WILL_FOCUS, &[ENEMY_PROWLERS]);
        state.players[0].hero = Hero::Goldyx;
        state.players[0].hand = vec![CardId::from(CARD_GOLDYX_WILL_FOCUS), CardId::from(CARD_RAGE)];
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS
            )),
            "Will Focus powered must NOT be offered in RangedSiege with only melee Rage"
        );
    }

    // In RangedSiege with Swiftness (powered Ranged Attack 3): Will Focus powered MUST be offered.
    {
        let (mut state, undo) = setup_card_combat(CARD_GOLDYX_WILL_FOCUS, &[ENEMY_PROWLERS]);
        state.players[0].hero = Hero::Goldyx;
        state.players[0].hand = vec![
            CardId::from(CARD_GOLDYX_WILL_FOCUS),
            CardId::from(CARD_SWIFTNESS),
        ];
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS
            )),
            "Will Focus powered MUST be offered in RangedSiege with Swiftness target"
        );
    }
}

#[test]
fn whirlwind_basic_multiple_enemies_creates_pending() {
    // Two enemies → pending choice needed
    let (mut state, mut undo) = setup_card_combat(CARD_WHIRLWIND, &[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have pending SelectCombatEnemy with 2 eligible enemies
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::SelectCombatEnemy { eligible_enemy_ids, .. }) => {
            assert_eq!(eligible_enemy_ids.len(), 2);
        }
        other => panic!("Expected SelectCombatEnemy pending, got {:?}", other),
    }

    // Resolve choice: pick first enemy (prowlers)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ResolveChoice { choice_index: 0 }
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal.epoch);

    // Prowlers should have skip-attack modifier
    let has_skip = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    assert!(has_skip, "chosen prowlers should have skip attack");
}

#[test]
fn chill_basic_excludes_ice_resistant_enemies() {
    // Chill basic: exclude_arcane_immune + exclude_resistance(Ice).
    // zombie_horde has Ice resistance → should be excluded.
    let (mut state, mut undo) = setup_card_combat(CARD_CHILL, &[ENEMY_PROWLERS, ENEMY_ZOMBIE_HORDE]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CHILL
    )).expect("chill basic should be playable");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Only prowlers eligible (zombie_horde excluded for Ice resistance)
    // → auto-resolve on prowlers
    assert!(state.players[0].pending.active.is_none(), "should auto-resolve single eligible");
    let has_skip = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    assert!(has_skip, "prowlers should have skip attack from chill");

    // Should also have remove_fire_resistance modifier
    let has_remove_fire = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RemoveFireResistance)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    assert!(has_remove_fire, "chill basic should remove fire resistance");
}

#[test]
fn chill_basic_targets_ice_resistant_enemy_after_resistance_removal() {
    const ENEMY_0: &str = "enemy_0";

    let (mut state, mut undo) = setup_card_combat(CARD_CHILL, &[ENEMY_ICE_MAGES]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].hand = vec![CardId::from(CARD_EXPOSE), CardId::from(CARD_CHILL)];
    for color in [ManaColor::White, ManaColor::Blue] {
        state.players[0].pure_mana.push(ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    // Without prior resistance removal, Chill finds no non-Ice-resistant enemy and fizzles.
    {
        let mut without_removal = state.clone();
        let mut without_undo = undo.clone();
        let legal = enumerate_legal_actions_with_undo(&without_removal, 0, &without_undo);
        let chill_action = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CHILL))
            .expect("chill basic should be playable")
            .clone();
        apply_legal_action(&mut without_removal, &mut without_undo, 0, &chill_action, legal.epoch)
            .unwrap();
        assert!(
            !without_removal
                .active_modifiers
                .iter()
                .any(|m| matches!(m.effect, ModifierEffect::EnemySkipAttack | ModifierEffect::RemoveFireResistance)),
            "chill basic must fizzle when Ice Mages still has Ice resistance"
        );
    }

    // Play Expose basic to remove Ice Mages' resistances first.
    let legal_expose = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let expose_action = legal_expose
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_EXPOSE))
        .expect("expose basic should be playable")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &expose_action, legal_expose.epoch).unwrap();

    // Now Chill basic targets Ice Mages and applies skip attack + remove fire resistance.
    let legal_chill = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let chill_action = legal_chill
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CHILL))
        .expect("chill basic should be playable after expose")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &chill_action, legal_chill.epoch).unwrap();

    assert!(state.players[0].pending.active.is_none());
    assert!(
        state.active_modifiers.iter().any(|m| {
            matches!(m.effect, ModifierEffect::EnemySkipAttack)
                && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == ENEMY_0)
        }),
        "chill basic should skip Ice Mages' attack after Ice resistance is removed"
    );
    assert!(
        state.active_modifiers.iter().any(|m| {
            matches!(m.effect, ModifierEffect::RemoveFireResistance)
                && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == ENEMY_0)
        }),
        "chill basic should push RemoveFireResistance on Ice Mages after Ice resistance is removed"
    );
}

#[test]
fn chill_powered_reduces_armor() {
    // Chill powered: skip attack + armor -4 (min 1)
    let (mut state, mut undo) = setup_card_combat(CARD_CHILL, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::Blue);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CHILL
    )).expect("chill powered should be playable");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Check armor modifier on prowlers
    let prowlers = &state.combat.as_ref().unwrap().enemies[0];
    let (armor_change, armor_min) =
        crate::combat_resolution::get_enemy_armor_modifier(&state.active_modifiers, prowlers);
    assert_eq!(armor_change, -4, "chill powered should reduce armor by 4");
    assert_eq!(armor_min, 1, "minimum armor should be 1");
}

#[test]
fn tremor_basic_choice_single_enemy_or_all() {
    // Tremor basic: Choice between SelectCombatEnemy(-3) and AllEnemies(-2).
    let (mut state, mut undo) = setup_card_combat(CARD_TREMOR, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TREMOR
    )).expect("tremor basic should be playable");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should create a pending choice (Choice between two options)
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 2, "tremor should offer 2 options");
        }
        other => panic!("Expected Choice pending, got {:?}", other),
    }

    // Choose option 1 (AllEnemies -2 armor)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ResolveChoice { choice_index: 1 }
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal.epoch);

    // Should have AllEnemies scope armor modifier
    let has_all_enemy_armor = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor, amount: -2, minimum: 1, ..
        }) && matches!(&m.scope, ModifierScope::AllEnemies)
    });
    assert!(has_all_enemy_armor, "all-enemies -2 armor modifier should be present");
}

#[test]
fn expose_basic_select_enemy_then_ranged_attack() {
    // Expose basic: Compound([SelectCombatEnemy { nullify_fortified, remove_resistances }, GainAttack(2, Ranged)])
    // Single enemy → auto-resolve select, then continuation gives ranged attack 2.
    let (mut state, mut undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_DIGGERS]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_EXPOSE
    )).expect("expose basic should be playable");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Single enemy → auto-resolve, no pending
    assert!(state.players[0].pending.active.is_none(), "single enemy should auto-resolve");

    // Diggers should have nullify_fortified + remove_resistances modifiers
    let has_nullify_fort = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::AbilityNullifier {
            ability: Some(EnemyAbilityType::Fortified), ..
        }) && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    assert!(has_nullify_fort, "expose should nullify diggers' fortification");

    let has_remove_res = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RemoveResistances)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    assert!(has_remove_res, "expose should remove diggers' resistances");

    // Continuation: GainAttack 2 Ranged should have been applied
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged, 2,
        "expose basic should grant Ranged Attack 2 via continuation"
    );
}

#[test]
fn expose_basic_multi_enemy_pending_then_continuation() {
    // Two enemies: SelectCombatEnemy creates pending. After resolving, continuation gives ranged attack.
    let (mut state, mut undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_DIGGERS, ENEMY_PROWLERS]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_EXPOSE
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have SelectCombatEnemy pending with continuation
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::SelectCombatEnemy { eligible_enemy_ids, continuation, .. }) => {
            assert_eq!(eligible_enemy_ids.len(), 2);
            assert!(!continuation.is_empty(), "should have GainAttack continuation");
        }
        other => panic!("Expected SelectCombatEnemy pending, got {:?}", other),
    }

    // Resolve choice: pick diggers
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ResolveChoice { choice_index: 0 }
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal.epoch);

    // After resolution, continuation should have fired: ranged attack 2
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged, 2,
        "expose continuation should grant Ranged Attack 2"
    );
    // No more pending
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn chilling_stare_basic_is_choice() {
    use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierScope, ModifierSource};
    use mk_types::ids::ModifierId;

    // Chilling stare basic: Choice([Influence 3, SelectCombatEnemy { nullify_all_attack_abilities }])
    let (mut state, mut undo) = setup_card_combat(CARD_CHILLING_STARE, &[ENEMY_PROWLERS]);
    // Use Block phase with Diplomacy so influence option is not pruned.
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("test_diplomacy"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_DIPLOMACY),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::InfluenceCardsInCombat,
        },
        created_at_round: 1,
        created_by_player_id: player_id,
    });

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CHILLING_STARE
    )).expect("chilling_stare basic should be playable in combat");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should be a Choice pending (influence or select enemy)
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 2);
        }
        other => panic!("Expected Choice pending, got {:?}", other),
    }

    // Choose option 0 (influence 3)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ResolveChoice { choice_index: 0 }
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal.epoch);

    assert_eq!(state.players[0].influence_points, 3, "should gain 3 influence");
}

#[test]
fn chilling_stare_basic_select_enemy_nullifies_abilities() {
    // Without Diplomacy, Influence is filtered in combat → SelectCombatEnemy auto-resolves.
    let (mut state, mut undo) = setup_card_combat(CARD_CHILLING_STARE, &[ENEMY_PROWLERS]);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CHILLING_STARE
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Influence filtered out in combat → SelectCombatEnemy is only option → auto-resolves.
    // Single enemy → auto-resolve. Should have AbilityNullifier modifiers.
    let nullifier_count = state.active_modifiers.iter().filter(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::AbilityNullifier { .. })
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    }).count();
    // 7 ability nullifiers: Swift, Brutal, Poison, Paralyze, Vampiric, Assassination, Cumbersome
    assert_eq!(nullifier_count, 7, "should push 7 AbilityNullifier modifiers");
}

#[test]
fn expose_powered_all_enemies_fortification_nullified() {
    // Expose powered: Compound([Choice([all nullify fort, all remove res]), GainAttack(3, Ranged)])
    let (mut state, mut undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_DIGGERS, ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::White);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_EXPOSE
    )).expect("expose powered should be playable");
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // Should have Choice pending (nullify fortification OR remove resistances)
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 2);
        }
        other => panic!("Expected Choice pending, got {:?}", other),
    }

    // Choose option 0 (nullify fortification for all)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve = legal.actions.iter().find(|a| matches!(a,
        LegalAction::ResolveChoice { choice_index: 0 }
    )).unwrap();
    let _ = apply_legal_action(&mut state, &mut undo, 0, resolve, legal.epoch);

    // AllEnemies scope nullify-fortified modifier
    let has_nullify_fort = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, mk_types::modifier::ModifierEffect::AbilityNullifier {
            ability: Some(EnemyAbilityType::Fortified), ..
        }) && matches!(&m.scope, ModifierScope::AllEnemies)
    });
    assert!(has_nullify_fort, "should have AllEnemies fortification nullifier");

    // Continuation: GainAttack 3 Ranged
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged, 3,
        "expose powered should grant Ranged Attack 3"
    );
}

#[test]
fn card_data_whirlwind_template_fields() {
    let card = mk_data::cards::get_spell_card(CARD_WHIRLWIND).unwrap();
    match &card.basic_effect {
        CardEffect::SelectCombatEnemy { template } => {
            assert!(template.skip_attack);
            assert!(!template.defeat);
        }
        _ => panic!("Expected SelectCombatEnemy"),
    }
    match &card.powered_effect {
        CardEffect::SelectCombatEnemy { template } => {
            assert!(template.defeat);
            assert!(!template.skip_attack);
        }
        _ => panic!("Expected SelectCombatEnemy"),
    }
}

#[test]
fn card_data_chill_template_fields() {
    let card = mk_data::cards::get_spell_card(CARD_CHILL).unwrap();
    match &card.basic_effect {
        CardEffect::SelectCombatEnemy { template } => {
            assert!(template.exclude_arcane_immune);
            assert_eq!(template.exclude_resistance, Some(ResistanceElement::Ice));
            assert!(template.skip_attack);
            assert!(template.remove_fire_resistance);
        }
        _ => panic!("Expected SelectCombatEnemy"),
    }
    match &card.powered_effect {
        CardEffect::SelectCombatEnemy { template } => {
            assert!(template.skip_attack);
            assert_eq!(template.armor_change, -4);
            assert_eq!(template.armor_minimum, 1);
        }
        _ => panic!("Expected SelectCombatEnemy"),
    }
}

#[test]
fn card_data_tremor_template_fields() {
    let card = mk_data::cards::get_spell_card(CARD_TREMOR).unwrap();
    // Basic: Choice of two
    match &card.basic_effect {
        CardEffect::Choice { options } => {
            assert_eq!(options.len(), 2);
            assert!(matches!(&options[0], CardEffect::SelectCombatEnemy { .. }));
            assert!(matches!(&options[1], CardEffect::ApplyModifier { .. }));
        }
        _ => panic!("Expected Choice"),
    }
    // Powered: fortified_armor_change on SelectCombatEnemy option
    match &card.powered_effect {
        CardEffect::Choice { options } => {
            match &options[0] {
                CardEffect::SelectCombatEnemy { template } => {
                    assert_eq!(template.armor_change, -3);
                    assert_eq!(template.fortified_armor_change, Some(-6));
                }
                _ => panic!("Expected SelectCombatEnemy"),
            }
        }
        _ => panic!("Expected Choice"),
    }
}

#[test]
fn card_data_expose_structure() {
    let card = mk_data::cards::get_spell_card(CARD_EXPOSE).unwrap();
    // Basic: Compound([SelectCombatEnemy, GainAttack])
    match &card.basic_effect {
        CardEffect::Compound { effects } => {
            assert_eq!(effects.len(), 2);
            match &effects[0] {
                CardEffect::SelectCombatEnemy { template } => {
                    assert!(template.nullify_fortified);
                    assert!(template.remove_resistances);
                }
                _ => panic!("Expected SelectCombatEnemy"),
            }
            assert!(matches!(&effects[1], CardEffect::GainAttack { amount: 2, combat_type: CombatType::Ranged, .. }));
        }
        _ => panic!("Expected Compound"),
    }
    // Powered: Compound([Choice, GainAttack])
    match &card.powered_effect {
        CardEffect::Compound { effects } => {
            assert_eq!(effects.len(), 2);
            assert!(matches!(&effects[0], CardEffect::Choice { .. }));
            assert!(matches!(&effects[1], CardEffect::GainAttack { amount: 3, combat_type: CombatType::Ranged, .. }));
        }
        _ => panic!("Expected Compound"),
    }
}

#[test]
fn card_data_chilling_stare_structure() {
    let card = mk_data::cards::get_card(CARD_CHILLING_STARE).unwrap();
    match &card.basic_effect {
        CardEffect::Choice { options } => {
            assert_eq!(options.len(), 2);
            assert!(matches!(&options[0], CardEffect::GainInfluence { amount: 3 }));
            assert!(matches!(&options[1], CardEffect::SelectCombatEnemy { .. }));
        }
        _ => panic!("Expected Choice"),
    }
    match &card.powered_effect {
        CardEffect::Choice { options } => {
            assert_eq!(options.len(), 2);
            assert!(matches!(&options[0], CardEffect::GainInfluence { amount: 5 }));
            match &options[1] {
                CardEffect::SelectCombatEnemy { template } => {
                    assert!(template.skip_attack);
                    assert!(template.exclude_arcane_immune);
                }
                _ => panic!("Expected SelectCombatEnemy"),
            }
        }
        _ => panic!("Expected Choice"),
    }
}

// =============================================================================
// Cure/Disease tests
// =============================================================================

#[test]
fn cure_basic_removes_wounds_and_draws_cards() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![
        CardId::from(CARD_CURE),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE
    )).expect("cure basic should be playable with wounds in hand");
    let mut undo = UndoStack::new();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    // 2 wounds removed, 2 cards drawn
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "wounds should be removed from hand");
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_STAMINA));
    assert!(state.players[0].deck.is_empty(), "deck should be empty after drawing");
}

#[test]
fn cure_basic_heals_partial_wounds() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![
        CardId::from(CARD_CURE),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
    ];
    state.players[0].deck = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_RAGE)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE
    )).unwrap();
    let mut undo = UndoStack::new();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_STAMINA));
    assert_eq!(state.players[0].deck.len(), 1);
    assert_eq!(state.players[0].healing_points, 1);
}

#[test]
fn cure_not_playable_without_wounds() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_CURE), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_cure_basic = legal.actions.iter().any(|a| matches!(a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE
    ));
    assert!(!has_cure_basic, "cure basic should not be playable without wounds");
}

#[test]
fn disease_powered_sets_armor_to_1_for_blocked_enemies() {
    let (mut state, _undo) = setup_card_combat(CARD_CURE, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::Green);
    state.combat.as_mut().unwrap().enemies[0].is_blocked = true;
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE
    )).expect("cure powered (disease) should be playable in combat");
    let mut undo = UndoStack::new();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    let has_armor_mod = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, ModifierEffect::EnemyStat { stat: ModEnemyStat::Armor, amount, minimum, .. }
            if *amount == -100 && *minimum == 1)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    assert!(has_armor_mod, "disease should set armor to 1 for blocked enemy");
}

#[test]
fn disease_skipped_when_no_enemies_blocked() {
    let (mut state, _undo) = setup_card_combat(CARD_CURE, &[ENEMY_PROWLERS]);
    // Disease is dominated in RangedSiege; use Attack phase for this test.
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    give_strong_spell_mana(&mut state, ManaColor::Green);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE
    )).expect("cure powered should be playable in combat");
    let mut undo = UndoStack::new();
    let modifiers_before = state.active_modifiers.len();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    assert_eq!(state.active_modifiers.len(), modifiers_before,
        "disease should not add modifiers when no enemies blocked");
}

#[test]
fn disease_not_playable_outside_combat() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_CURE)];
    give_strong_spell_mana(&mut state, ManaColor::Green);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_disease = legal.actions.iter().any(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE
    ));
    assert!(!has_disease, "cure powered (disease) should not be playable outside combat");
}

#[test]
fn disease_affects_multiple_blocked_enemies() {
    let (mut state, _undo) = setup_card_combat(CARD_CURE, &[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    give_strong_spell_mana(&mut state, ManaColor::Green);

    let combat = state.combat.as_mut().unwrap();
    combat.enemies[0].is_blocked = true;
    combat.enemies[1].is_blocked = true;
    combat.phase = CombatPhase::Block;

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal.actions.iter().find(|a| matches!(a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE
    )).unwrap();
    let mut undo = UndoStack::new();
    let _ = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch);

    let enemy_0_mod = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, ModifierEffect::EnemyStat { stat: ModEnemyStat::Armor, .. })
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
    });
    let enemy_1_mod = state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, ModifierEffect::EnemyStat { stat: ModEnemyStat::Armor, .. })
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_1")
    });
    assert!(enemy_0_mod, "disease should affect enemy_0");
    assert!(enemy_1_mod, "disease should affect enemy_1");
}

#[test]
fn tremor_and_cure_require_green_mana_not_red_or_white() {
    // Tremor in combat: castable with Green mana, NOT with Red mana only.
    let (mut tremor_green, _) = setup_card_combat(CARD_TREMOR, &[ENEMY_PROWLERS]);
    tremor_green.source.dice.clear();
    tremor_green.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions(&tremor_green, 0);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TREMOR
        )),
        "Tremor should be castable with Green mana"
    );

    let (mut tremor_red, _) = setup_card_combat(CARD_TREMOR, &[ENEMY_PROWLERS]);
    tremor_red.source.dice.clear();
    tremor_red.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions(&tremor_red, 0);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TREMOR
        )),
        "Tremor must NOT be castable with only Red mana"
    );

    // Cure outside combat with wound in hand: castable with Green mana, NOT with White mana only.
    let mut cure_green = setup_game(vec![CARD_CURE, CARD_WOUND]);
    cure_green.source.dice.clear();
    cure_green.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions(&cure_green, 0);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE
        )),
        "Cure should be castable with Green mana"
    );

    let mut cure_white = setup_game(vec![CARD_CURE, CARD_WOUND]);
    cure_white.source.dice.clear();
    cure_white.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions(&cure_white, 0);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE
        )),
        "Cure must NOT be castable with only White mana"
    );
}

#[test]
fn cure_playable_with_zero_hand_wounds_and_wounded_unit_adds_healing_points() {
    use mk_data::units::UNIT_PEASANTS;

    let mut state = setup_game(vec![CARD_CURE, CARD_MARCH]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut wounded_unit = crate::make_unit("u_peasant", UNIT_PEASANTS, 1, true);
    wounded_unit.state = UnitState::Spent;
    state.players[0].units.push(wounded_unit);
    let deck_before = state.players[0].deck.len();

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE))
        .expect("Cure basic should be playable with 0 hand wounds and a wounded unit")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    assert_eq!(state.players[0].healing_points, 2, "Cure must add 2 healing_points when 0 hand wounds removed");
    assert_eq!(state.players[0].deck.len(), deck_before, "Cure draws 0 cards when 0 hand wounds healed this turn");
    assert!(!undo.is_checkpoint_active(), "Cure without drawing must remain undoable");

    // SpendHealingOnUnit should now be available to heal the wounded unit with Cure's healing_points.
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let spend = legal2
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u_peasant"
        ))
        .expect("SpendHealingOnUnit should be legal with Cure's healing_points")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &spend, legal2.epoch).unwrap();
    assert!(!state.players[0].units[0].wounded);
    assert_eq!(state.players[0].healing_points, 1);
}

#[test]
fn cure_draws_for_all_hand_wounds_healed_this_turn_and_readies_healed_units() {
    use mk_data::units::{UNIT_FORESTERS, UNIT_PEASANTS};

    let mut state = setup_game(vec![CARD_TRANQUILITY, CARD_CURE, CARD_WOUND, CARD_WOUND]);
    state.source.dice.clear();
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
    ];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    // One spent wounded unit (will be healed before Cure) and one spent unwounded unit (not healed this turn).
    let mut healed_peasant = crate::make_unit("u_peasant", UNIT_PEASANTS, 1, true);
    healed_peasant.state = UnitState::Spent;
    let mut unhealed_forester = crate::make_unit("u_forester", UNIT_FORESTERS, 1, false);
    unhealed_forester.state = UnitState::Spent;
    state.players[0].units.push(healed_peasant);
    state.players[0].units.push(unhealed_forester);
    state.players[0].healing_points = 1;

    let mut undo = UndoStack::new();
    // 1. Heal spent peasant via SpendHealingOnUnit -> units_healed_this_turn = ["u_peasant"], state stays Spent.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_peasant"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert_eq!(state.players[0].healing_points, 0);

    // 2. Heal 1 hand wound via Tranquility basic (choice 0 = GainHealing { amount: 1 }) -> wounds_healed_from_hand_this_turn = 1.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRANQUILITY),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 1);

    // 3. Cast Cure basic with 1 remaining hand wound and 3 cards in deck:
    //    - Heals remaining 1 hand wound -> wounds_healed_from_hand_this_turn = 2
    //    - Leftover 1 healing -> healing_points = 1
    //    - Draws 2 cards (for all wounds healed from hand this turn, not just Cure's 1)
    //    - Readies u_peasant (healed this turn), leaves u_forester Spent.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let cure_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE))
        .expect("Cure should be playable")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &cure_action, legal.epoch).unwrap();

    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 2);
    assert_eq!(state.players[0].healing_points, 1);
    assert_eq!(state.players[0].hand.len(), 2, "must draw 2 cards for 2 hand wounds healed this turn");
    assert_eq!(state.players[0].deck.len(), 1);
    assert_eq!(state.players[0].units[0].state, UnitState::Ready, "healed unit must be readied by Cure");
    assert_eq!(state.players[0].units[1].state, UnitState::Spent, "unhealed unit must remain Spent");
}

#[test]
fn cure_playable_for_prior_hand_wound_draw_or_prior_healed_spent_unit() {
    use mk_data::units::UNIT_PEASANTS;

    // Case A: 0 hand wounds, 0 wounded units, prior hand wound healed this turn + non-empty deck -> playable.
    let mut state = setup_game(vec![CARD_CURE, CARD_MARCH]);
    state.source.dice.clear();
    state.players[0].deck = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_RAGE)];
    state.players[0].wounds_healed_from_hand_this_turn = 2;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE))
        .expect("Cure should be playable when wounds_healed_from_hand_this_turn > 0 and deck non-empty")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    assert_eq!(state.players[0].healing_points, 2);
    assert_eq!(state.players[0].deck.len(), 0);
    assert_eq!(state.players[0].hand.len(), 3); // MARCH + 2 drawn

    // Case B: 0 hand wounds, 0 wounded units, prior hand wound healed, but deck empty -> NOT playable.
    let mut state_empty_deck = setup_game(vec![CARD_CURE, CARD_MARCH]);
    state_empty_deck.source.dice.clear();
    state_empty_deck.players[0].deck.clear();
    state_empty_deck.players[0].wounds_healed_from_hand_this_turn = 1;
    state_empty_deck.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal_empty = enumerate_legal_actions(&state_empty_deck, 0);
    assert!(!legal_empty.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE
    )));

    // Case C: 0 hand wounds, 0 wounded units, 0 hand wounds healed, 1 spent unit in units_healed_this_turn -> playable.
    let mut state_unit = setup_game(vec![CARD_CURE, CARD_MARCH]);
    state_unit.source.dice.clear();
    let mut spent_healed = crate::make_unit("u_peasant", UNIT_PEASANTS, 1, false);
    spent_healed.state = UnitState::Spent;
    state_unit.players[0].units.push(spent_healed);
    state_unit.players[0].units_healed_this_turn.push(mk_types::ids::UnitInstanceId::from("u_peasant"));
    state_unit.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo_unit = UndoStack::new();
    let legal_unit = enumerate_legal_actions_with_undo(&state_unit, 0, &undo_unit);
    let action_unit = legal_unit
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE))
        .expect("Cure should be playable when a spent unit was healed this turn")
        .clone();
    apply_legal_action(&mut state_unit, &mut undo_unit, 0, &action_unit, legal_unit.epoch).unwrap();
    assert_eq!(state_unit.players[0].units[0].state, UnitState::Ready);
    assert_eq!(state_unit.players[0].healing_points, 2);
}

#[test]
fn cure_fires_golden_grail_fame_and_draw_hooks() {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};

    let mut state = setup_game(vec![CARD_CURE, CARD_WOUND]);
    state.source.dice.clear();
    state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
    ];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("gg_fame"),
        source: ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_GOLDEN_GRAIL),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::GoldenGrailFameTracking {
            remaining_healing_points: 2,
        },
        created_at_round: 1,
        created_by_player_id: player_id.clone(),
    });
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("gg_draw"),
        source: ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_GOLDEN_GRAIL),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::GoldenGrailDrawOnHeal,
        created_at_round: 1,
        created_by_player_id: player_id,
    });

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE))
        .expect("Cure should be playable")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    // 1 hand wound healed: +1 fame from GoldenGrailFameTracking, +1 card from Cure, +1 card from GoldenGrailDrawOnHeal.
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.players[0].healing_points, 1);
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 1);
    assert_eq!(state.players[0].hand.len(), 2, "1 draw from Cure + 1 draw from GoldenGrailDrawOnHeal");
}

// =========================================================================
// Mana source die powering
// =========================================================================

#[test]
fn march_powered_available_with_green_source_die() {
    let mut state = setup_game(vec![CARD_MARCH]);
    setup_source_dice(&mut state, vec![(ManaColor::Green, false)]);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        powered,
        "march powered should be available with green source die"
    );
}

#[test]
fn march_powered_available_with_gold_source_die_during_day() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Day;
    setup_source_dice(&mut state, vec![(ManaColor::Gold, false)]);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        powered,
        "march powered should be available with gold source die during day"
    );
}

#[test]
fn march_powered_not_available_with_depleted_source_die() {
    let mut state = setup_game(vec![CARD_MARCH]);
    setup_source_dice(&mut state, vec![(ManaColor::Green, true)]);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        !powered,
        "march powered should NOT be available with depleted source die"
    );
}

#[test]
fn march_powered_not_available_with_taken_source_die() {
    let mut state = setup_game(vec![CARD_MARCH]);
    setup_source_dice(&mut state, vec![(ManaColor::Green, false)]);
    // Mark die as taken by another player
    state.source.dice[0].taken_by_player_id = Some(PlayerId::from("other_player"));

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        !powered,
        "march powered should NOT be available when source die is taken by another player"
    );
}

#[test]
fn march_powered_not_available_with_wrong_color_source_die() {
    let mut state = setup_game(vec![CARD_MARCH]);
    // March needs green, source only has red
    setup_source_dice(&mut state, vec![(ManaColor::Red, false)]);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        !powered,
        "march powered should NOT be available with wrong color source die"
    );
}

#[test]
fn march_powered_not_available_after_source_die_already_used_this_turn() {
    let mut state = setup_game(vec![CARD_MARCH]);
    setup_source_dice(&mut state, vec![(ManaColor::Green, false)]);
    // Player already used a source die this turn
    state.players[0]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        !powered,
        "march powered should NOT be available when source die already used this turn"
    );
}

#[test]
fn march_powered_not_available_with_black_source_die_for_action_card() {
    // Black mana can only power spells, not action cards
    let mut state = setup_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    setup_source_dice(&mut state, vec![(ManaColor::Black, false)]);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        !powered,
        "march powered should NOT be available with black source die (action cards can't use black)"
    );
}

#[test]
fn gold_source_die_depleted_at_night() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    // Gold die should be depleted at night
    setup_source_dice(&mut state, vec![(ManaColor::Gold, true)]);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(
        !powered,
        "gold source die should be depleted at night and not available for powering"
    );
}

#[test]
fn source_die_preferred_when_token_also_available() {
    // Both a green token and a green source die are available.
    // Powered should definitely be available.
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    setup_source_dice(&mut state, vec![(ManaColor::Green, false)]);

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(powered, "march powered should be available with both token and source die");
}

// =========================================================================
// Mana source die: execution (consume_mana_payment integration)
// =========================================================================

#[test]
fn play_card_powered_consumes_source_die() {
    let mut state = setup_game(vec![CARD_MARCH]);
    setup_source_dice(&mut state, vec![(ManaColor::Green, false)]);

    crate::card_play::play_card(&mut state, 0, 0, true, None).unwrap();

    // Die should be marked as taken
    assert_eq!(
        state.source.dice[0].taken_by_player_id,
        Some(state.players[0].id.clone()),
        "source die should be marked as taken by player after powered play"
    );
    // Player should have the die ID tracked
    assert!(
        state.players[0].used_die_ids.contains(&state.source.dice[0].id),
        "player should track used die ID"
    );
    // USED_MANA_FROM_SOURCE flag should be set
    assert!(
        state.players[0]
            .flags
            .contains(PlayerFlags::USED_MANA_FROM_SOURCE),
        "USED_MANA_FROM_SOURCE flag should be set after using source die"
    );
    // Card effect should have resolved (march powered = 4 move)
    assert_eq!(state.players[0].move_points, 4);
}

#[test]
fn play_card_powered_with_token_and_die_creates_pending_choice() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    setup_source_dice(&mut state, vec![(ManaColor::Green, false)]);

    let result = crate::card_play::play_card(&mut state, 0, 0, true, None).unwrap();

    // Multiple mana sources → pending choice
    assert!(
        matches!(result, crate::card_play::CardPlayResult::PendingChoice),
        "should create pending choice when multiple mana sources available"
    );
    // Pending should be a ManaSourceSelect choice
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 2, "should have 2 mana source options (token + die)");
            match &choice.resolution {
                mk_types::pending::ChoiceResolution::ManaSourceSelect { payments, .. } => {
                    use mk_types::pending::{CardManaPayment, CardManaSource};

                    let [
                        CardManaPayment::Single(CardManaSource::Spend(token)),
                        CardManaPayment::Single(CardManaSource::Spend(die)),
                    ] = payments.as_slice() else {
                        panic!("Expected two single-source payments");
                    };
                    assert_eq!(token.source_type, mk_types::enums::ManaSourceType::Token);
                    assert_eq!(die.source_type, mk_types::enums::ManaSourceType::Die);
                }
                other => panic!("Expected ManaSourceSelect resolution, got {:?}", other),
            }
        }
        other => panic!("Expected Choice pending, got {:?}", other),
    }
    // Neither source should be consumed yet
    assert_eq!(state.players[0].pure_mana.len(), 1, "token not consumed yet");
    assert!(state.source.dice[0].taken_by_player_id.is_none(), "die not taken yet");
}

#[test]
fn play_card_powered_uses_source_die_when_only_wrong_color_tokens() {
    let mut state = setup_game(vec![CARD_MARCH]);
    // Has red token (wrong color for march which needs green)
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    // Has green source die (correct color)
    setup_source_dice(&mut state, vec![(ManaColor::Green, false)]);

    crate::card_play::play_card(&mut state, 0, 0, true, None).unwrap();

    // Red token should still be there (wrong color, not consumed)
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    // Source die should be taken
    assert_eq!(
        state.source.dice[0].taken_by_player_id,
        Some(state.players[0].id.clone()),
    );
    assert_eq!(state.players[0].move_points, 4);
}

// =========================================================================
// Crystal Joy (PoweredBy::Single(Blue)) — Blue-only powered card
// =========================================================================

#[test]
fn crystal_joy_only_blue_powers_it() {
    let mut state = setup_game(vec![CARD_GOLDYX_CRYSTAL_JOY]);
    state.source.dice.clear();
    // Red, Green, and White tokens alone must NOT power Crystal Joy.
    for color in [ManaColor::Red, ManaColor::Green, ManaColor::White] {
        state.players[0].pure_mana.push(ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    let legal = enumerate_legal_actions(&state, 0);
    let powered_without_blue = legal
        .actions
        .iter()
        .filter(|a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
        })
        .count();
    assert_eq!(powered_without_blue, 0, "Red/Green/White alone must not power Crystal Joy");

    // Adding a Blue token emits exactly 1 powered action for Blue.
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let powered: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
        })
        .collect();
    assert_eq!(powered.len(), 1, "Only Blue powers Crystal Joy");
    match &powered[0] {
        LegalAction::PlayCardPowered { mana_color, .. } => {
            assert_eq!(*mana_color, Some(BasicManaColor::Blue));
        }
        _ => unreachable!(),
    }
}

#[test]
fn crystal_joy_powered_play_consumes_blue_and_rejects_red() {
    let mut state = setup_game(vec![CARD_GOLDYX_CRYSTAL_JOY]);
    // Clear source dice so only tokens are mana sources
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    // Red alone cannot pay for Blue-only Crystal Joy.
    let err = crate::card_play::play_card(&mut state, 0, 0, true, Some(BasicManaColor::Red));
    assert!(err.is_err(), "Red alone must not power Crystal Joy");

    // Adding Blue lets powered play consume Blue token and leave Red token intact.
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    crate::card_play::play_card(&mut state, 0, 0, true, Some(BasicManaColor::Blue)).unwrap();

    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
}

#[test]
fn crystal_joy_gold_token_affords_blue_only() {
    let mut state = setup_game(vec![CARD_GOLDYX_CRYSTAL_JOY]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let powered: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
        })
        .collect();
    assert_eq!(powered.len(), 1, "Gold token should power Blue-only Crystal Joy with 1 action");
    match &powered[0] {
        LegalAction::PlayCardPowered { mana_color, .. } => {
            assert_eq!(*mana_color, Some(BasicManaColor::Blue));
        }
        _ => unreachable!(),
    }
}

// =========================================================================
// Cross-system: Amulet mana override flows through to legal actions
// =========================================================================

/// AllowGoldAtNight override makes gold-die-powered cards appear in legal actions at night.
#[test]
fn amulet_override_flows_through_to_can_afford_powered() {
    use mk_types::ids::{ModifierId, SourceDieId};
    use mk_types::modifier::*;
    use mk_types::state::SourceDie;
    use mk_types::legal_action::LegalAction;

    // march: powered by green (4 move)
    let mut state = setup_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.round_phase = RoundPhase::PlayerTurns;

    // Clear all dice, then add only a depleted gold die
    state.source.dice.clear();
    state.source.dice.push(SourceDie {
        id: SourceDieId::from("gold_die_1"),
        color: ManaColor::Gold,
        is_depleted: true,
        taken_by_player_id: None,
    });
    // Clear any mana tokens/crystals so only the die matters
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();

    // Without override: gold die depleted → no powered play available
    let legal_no_override = enumerate_legal_actions(&state, 0);
    let has_powered_without = legal_no_override.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { .. }
    ));
    assert!(!has_powered_without, "Without override, gold die depleted → no powered play");

    // Add AllowGoldAtNight override
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("sun_amulet"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_AMULET_OF_THE_SUN),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::AllowGoldAtNight,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    // With override: gold die available → powered play should appear
    let legal_with_override = enumerate_legal_actions(&state, 0);
    let has_powered_with = legal_with_override.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { .. }
    ));
    assert!(has_powered_with, "With AllowGoldAtNight, gold die should be available for powered plays");
}

#[test]
fn improvisation_powered_available_in_combat_with_red_source_die() {
    // Improvisation is a red card. In combat (attack phase) with a red source die
    // available and USED_MANA_FROM_SOURCE not set, PlayCardPowered should be offered.
    // Improvisation powered = CardBoost { bonus: 2 }, which needs a target action card
    // whose powered effect is resolvable in combat.
    let mut state = setup_game(vec![CARD_IMPROVISATION, CARD_ARYTHEA_BATTLE_VERSATILITY]);
    setup_source_dice(&mut state, vec![(ManaColor::Red, false)]);

    // Enter combat so GainAttack/GainBlock are resolvable
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    // Verify flag is NOT set
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::USED_MANA_FROM_SOURCE),
        "precondition: USED_MANA_FROM_SOURCE should be false"
    );

    let legal = enumerate_legal_actions(&state, 0);
    let powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_IMPROVISATION),
    );
    assert!(
        powered,
        "improvisation powered should be available in combat with red source die; actions: {:?}",
        legal.actions
    );
}

// =========================================================================
// Rest: move-only cards pruned
// =========================================================================

#[test]
fn march_basic_pruned_during_rest() {
    // March basic = Move 2, which is useless during rest (can't move).
    let mut state = setup_game(vec![CARD_MARCH, CARD_CONCENTRATION]);
    state.players[0].flags.insert(PlayerFlags::HAS_RESTED_THIS_TURN);

    let legal = enumerate_legal_actions(&state, 0);
    let march_basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(!march_basic, "march basic (Move 2) should be pruned during rest");

    // Concentration basic = draw cards — not move-only, should still be offered
    let conc_basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION),
    );
    assert!(conc_basic, "concentration basic (Draw) should still be available during rest");
}

#[test]
fn march_powered_pruned_during_rest() {
    // March powered = Move 4, also useless during rest.
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].flags.insert(PlayerFlags::HAS_RESTED_THIS_TURN);
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let march_powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    assert!(!march_powered, "march powered (Move 4) should be pruned during rest");
}

#[test]
fn move_only_cards_pruned_after_combat() {
    // After combat, HAS_TAKEN_ACTION_THIS_TURN is set. Pure-move cards
    // (basic and powered) should be pruned since movement is impossible.
    let mut state = setup_game(vec![CARD_MARCH, CARD_STAMINA]);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let legal = enumerate_legal_actions(&state, 0);

    let march_basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    let march_powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH),
    );
    let stamina_basic = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_STAMINA),
    );
    let stamina_powered = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_STAMINA),
    );
    let sideways_move = legal.actions.iter().any(
        |a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Move, .. }),
    );

    assert!(!march_basic, "march basic (Move 2) should be pruned after combat");
    assert!(!march_powered, "march powered (Move 4) should be pruned after combat");
    assert!(!stamina_basic, "stamina basic (Move 2) should be pruned after combat");
    assert!(!stamina_powered, "stamina powered (Move 4) should be pruned after combat");
    assert!(!sideways_move, "sideways move should be pruned after combat");
}

#[test]
fn move_only_cards_pruned_after_action_or_pursuit_outside_pre_move() {
    let mut after_action = setup_game(vec![CARD_MARCH, CARD_STAMINA]);
    after_action.players[0].crystals.green = 1;
    after_action.players[0].crystals.blue = 1;
    after_action
        .players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    assert!(after_action.players[0].maze_entry.is_none());

    let legal = enumerate_legal_actions(&after_action, 0);
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. }
            if matches!(card_id.as_str(), CARD_MARCH | CARD_STAMINA)
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. }
            if matches!(card_id.as_str(), CARD_MARCH | CARD_STAMINA)
    )));

    let mut after_pursuit = setup_game(vec![CARD_MARCH, CARD_STAMINA]);
    after_pursuit.players[0].crystals.green = 1;
    after_pursuit.players[0].crystals.blue = 1;
    after_pursuit
        .players[0]
        .flags
        .insert(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    assert!(after_pursuit.players[0].maze_entry.is_none());

    let pursuit_legal = enumerate_legal_actions(&after_pursuit, 0);
    assert!(!pursuit_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. }
            if matches!(card_id.as_str(), CARD_MARCH | CARD_STAMINA)
    )));
    assert!(!pursuit_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. }
            if matches!(card_id.as_str(), CARD_MARCH | CARD_STAMINA)
    )));
    assert!(!pursuit_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardSideways {
            sideways_as: SidewaysAs::Move,
            ..
        }
    )));
}

#[test]
fn mandatory_discard_for_crystal_excludes_source_hand_card() {
    let mandatory = CardEffect::DiscardForCrystal { optional: false };
    let optional = CardEffect::DiscardForCrystal { optional: true };

    let state = setup_game(vec![CARD_MARCH, mk_data::cards::CARD_WOUND]);
    assert!(
        !crate::legal_actions::cards::is_effect_playable_for_enumeration(&state, 0, 0, &mandatory, None),
        "mandatory DiscardForCrystal must exclude the source card at hand_index 0"
    );
    assert!(
        crate::legal_actions::cards::is_effect_playable_for_enumeration(&state, 0, 0, &optional, None),
        "optional DiscardForCrystal remains playable without another non-wound card"
    );

    let state_with_second_card = setup_game(vec![CARD_MARCH, CARD_STAMINA]);
    assert!(
        crate::legal_actions::cards::is_effect_playable_for_enumeration(
            &state_with_second_card,
            0,
            0,
            &mandatory,
            None,
        ),
        "mandatory DiscardForCrystal is playable when another non-wound card exists"
    );

    assert!(
        !crate::legal_actions::cards::discard_costs_payable_with_hand(
            &mandatory,
            &[CardId::from(mk_data::cards::CARD_WOUND)],
        ),
        "discard_costs_payable_with_hand must reject mandatory DiscardForCrystal with only wounds left"
    );
    assert!(
        !crate::legal_actions::cards::discard_costs_payable_with_hand(&mandatory, &[]),
        "discard_costs_payable_with_hand must reject mandatory DiscardForCrystal with empty remaining hand"
    );
    assert!(
        crate::legal_actions::cards::discard_costs_payable_with_hand(
            &mandatory,
            &[CardId::from(CARD_STAMINA)],
        ),
        "discard_costs_payable_with_hand must allow mandatory DiscardForCrystal when a non-wound remains"
    );
    assert!(
        crate::legal_actions::cards::discard_costs_payable_with_hand(&optional, &[]),
        "discard_costs_payable_with_hand must allow optional DiscardForCrystal with empty remaining hand"
    );
}

#[test]
fn wings_of_night_pruned_in_attack_phase() {

    let (mut state, _undo) = setup_card_combat(CARD_WINGS_OF_WIND, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::White);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions(&state, 0);
    let has_powered = legal.actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND
        )
    });
    assert!(
        !has_powered,
        "wings_of_wind powered (Wings of Night) should be pruned during Attack phase"
    );
}

#[test]
fn wings_of_night_available_in_ranged_siege_and_block_phases() {

    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let (mut state, _undo) = setup_card_combat(CARD_WINGS_OF_WIND, &[ENEMY_PROWLERS]);
        give_strong_spell_mana(&mut state, ManaColor::White);
        state.combat.as_mut().unwrap().phase = phase;

        let legal = enumerate_legal_actions(&state, 0);
        let has_powered = legal.actions.iter().any(|a| {
            matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND
            )
        });
        assert!(
            has_powered,
            "wings_of_wind powered (Wings of Night) should remain available in {:?} phase",
            phase
        );
    }
}

#[test]
fn banner_of_fear_powered_phase_gating() {
    use mk_data::cards::CARD_BANNER_OF_FEAR;

    // Attack phase: pruned.
    let (mut state, _undo) = setup_card_combat(CARD_BANNER_OF_FEAR, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let legal = enumerate_legal_actions(&state, 0);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_FEAR
        )),
        "banner_of_fear powered must be pruned during Attack phase"
    );

    // RangedSiege & Block phases: available (free powered).
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let (mut state, _undo) = setup_card_combat(CARD_BANNER_OF_FEAR, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = phase;
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_FEAR
            )),
            "banner_of_fear powered should be available in {:?} phase",
            phase
        );
    }
}

#[test]
fn possess_enemy_available_in_attack_phase() {

    let (mut state, _undo) = setup_card_combat(CARD_CHARM, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut state, ManaColor::White);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

    let legal = enumerate_legal_actions(&state, 0);
    let has_powered = legal.actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CHARM
        )
    });
    assert!(
        has_powered,
        "charm powered (PossessEnemy) should remain available during Attack phase"
    );
}

// =========================================================================
// Exhaustive classification, state-dependent rules, and shared enumeration
// =========================================================================

fn card_actions_only(actions: &[LegalAction]) -> Vec<LegalAction> {
    actions
        .iter()
        .filter(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { .. }
                    | LegalAction::PlayCardPowered { .. }
                    | LegalAction::PlayCardSideways { .. }
            )
        })
        .cloned()
        .collect()
}

fn add_player_modifier(state: &mut GameState, id: &str, effect: mk_types::modifier::ModifierEffect) {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;

    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(id),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect,
        created_at_round: 1,
        created_by_player_id: pid,
    });
}

fn push_mana_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

#[test]
fn classification_structural_wrappers_for_pure_utility_and_combat_phases() {
    use crate::legal_actions::cards::{
        is_dominated_in_combat, is_influence_only, is_move_only, CombatPlayabilityContext,
    };
    use mk_types::effect::{CardDeckPosition, CardEndTurnEffect, EffectCondition, ScalingFactor};
    use mk_types::modifier::{ModifierEffect, RuleOverride};
    use mk_types::pending::SelectEnemyTemplate;

    const MOD_INFLUENCE_COMBAT: &str = "mod_influence_combat";
    const MOD_ADD_SIEGE: &str = "mod_add_siege";

    // Pure utility: Compound, Choice, Conditional (with & without else), Scaling, DiscardCost
    let pure_move_with_neutral = CardEffect::Compound {
        effects: vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainFame { amount: 1 },
            CardEffect::Disease,
        ],
    };
    assert!(is_move_only(&pure_move_with_neutral));
    assert!(!is_influence_only(&pure_move_with_neutral));

    let move_with_end_turn = CardEffect::Compound {
        effects: vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::ScheduleEndTurn {
                effect: CardEndTurnEffect::OfferDeckPlacement {
                    destination: CardDeckPosition::Top,
                    requires_non_empty_deck: false,
                },
            },
        ],
    };
    assert!(!is_move_only(&move_with_end_turn));

    let pure_influence_choice = CardEffect::Choice {
        options: vec![
            CardEffect::GainInfluence { amount: 2 },
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainInfluence { amount: 4 },
                    CardEffect::ChangeReputation { amount: -1 },
                ],
            },
        ],
    };
    assert!(is_influence_only(&pure_influence_choice));
    assert!(!is_move_only(&pure_influence_choice));

    let conditional_move_only = CardEffect::Conditional {
        condition: EffectCondition::InCombat,
        then_effect: Box::new(CardEffect::GainMove { amount: 2 }),
        else_effect: None,
    };
    assert!(is_move_only(&conditional_move_only));

    let conditional_with_attack_else = CardEffect::Conditional {
        condition: EffectCondition::InCombat,
        then_effect: Box::new(CardEffect::GainMove { amount: 2 }),
        else_effect: Some(Box::new(CardEffect::GainAttack {
            amount: 3,
            combat_type: CombatType::Melee,
            element: Element::Physical,
        })),
    };
    assert!(!is_move_only(&conditional_with_attack_else));

    let scaled_influence = CardEffect::Scaling {
        factor: ScalingFactor::PerCrystalColor,
        base_effect: Box::new(CardEffect::GainInfluence { amount: 1 }),
        bonus_per_count: Some(1),
        maximum: None,
    };
    assert!(is_influence_only(&scaled_influence));

    let discard_cost_move = CardEffect::DiscardCost {
        count: 1,
        filter_wounds: true,
        wounds_only: false,
        then_effect: Box::new(CardEffect::GainMove { amount: 3 }),
    };
    assert!(is_move_only(&discard_cost_move));

    // PeacefulMomentAction is not pure influence outside combat, and uses InfluenceCardsInCombat in combat.
    let peaceful_action = CardEffect::PeacefulMomentAction {
        influence: 4,
        allow_refresh: false,
    };
    assert!(!is_influence_only(&peaceful_action));
    assert!(!is_move_only(&peaceful_action));

    // DiscardForBonus and DiscardForAttack are never pure-move or pure-influence,
    // even when DiscardForBonus contains only a single Move or Influence option.
    let discard_for_bonus_move_only = CardEffect::DiscardForBonus {
        choice_options: vec![CardEffect::GainMove { amount: 2 }],
        bonus_per_card: 1,
        max_discards: 1,
        discard_filter: DiscardForBonusFilter::WoundOnly,
    };
    let discard_for_bonus_inf_only = CardEffect::DiscardForBonus {
        choice_options: vec![CardEffect::GainInfluence { amount: 2 }],
        bonus_per_card: 1,
        max_discards: 1,
        discard_filter: DiscardForBonusFilter::WoundOnly,
    };
    let discard_for_bonus_move_inf = CardEffect::DiscardForBonus {
        choice_options: vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainInfluence { amount: 2 },
        ],
        bonus_per_card: 1,
        max_discards: 1,
        discard_filter: DiscardForBonusFilter::WoundOnly,
    };
    assert!(!is_move_only(&discard_for_bonus_move_only));
    assert!(!is_influence_only(&discard_for_bonus_inf_only));
    assert!(!is_move_only(&discard_for_bonus_move_inf));
    assert!(!is_influence_only(&discard_for_bonus_move_inf));

    let discard_for_melee_attack = CardEffect::DiscardForAttack {
        attacks_by_color: vec![(
            BasicManaColor::Red,
            CardEffect::GainAttack {
                amount: 4,
                combat_type: CombatType::Melee,
                element: Element::Fire,
            },
        )],
        destination: HandCardDestination::Removed,
    };
    assert!(!is_move_only(&discard_for_melee_attack));
    assert!(!is_influence_only(&discard_for_melee_attack));

    let defeat_template = CardEffect::SelectCombatEnemy {
        template: SelectEnemyTemplate {
            defeat: true,
            ..Default::default()
        },
    };
    let skip_attack_template = CardEffect::SelectCombatEnemy {
        template: SelectEnemyTemplate {
            skip_attack: true,
            ..Default::default()
        },
    };

    // Combat phase checks against non-cumbersome enemy.
    let (mut state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    let rs_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::RangedSiege);
    let block_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::Block);
    let attack_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::Attack);
    let assign_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::AssignDamage);

    assert!(is_dominated_in_combat(&rs_ctx, &conditional_with_attack_else));
    assert!(is_dominated_in_combat(&block_ctx, &conditional_with_attack_else));
    assert!(!is_dominated_in_combat(&attack_ctx, &conditional_with_attack_else));
    assert!(!is_dominated_in_combat(&assign_ctx, &conditional_move_only));

    assert!(is_dominated_in_combat(&rs_ctx, &CardEffect::Disease));
    assert!(!is_dominated_in_combat(&block_ctx, &CardEffect::Disease));
    assert!(!is_dominated_in_combat(&attack_ctx, &CardEffect::Disease));

    assert!(is_dominated_in_combat(&rs_ctx, &defeat_template));
    assert!(is_dominated_in_combat(&block_ctx, &defeat_template));
    assert!(!is_dominated_in_combat(&attack_ctx, &defeat_template));
    assert!(!is_dominated_in_combat(&rs_ctx, &skip_attack_template));
    assert!(!is_dominated_in_combat(&block_ctx, &skip_attack_template));

    let attack_reduction_only_template = CardEffect::SelectCombatEnemy {
        template: SelectEnemyTemplate {
            attack_change: -1,
            attack_minimum: 0,
            single_attack_only: true,
            ..Default::default()
        },
    };
    let attack_and_armor_template = CardEffect::SelectCombatEnemy {
        template: SelectEnemyTemplate {
            attack_change: -1,
            attack_minimum: 0,
            armor_change: -1,
            armor_minimum: 1,
            ..Default::default()
        },
    };
    assert!(!is_dominated_in_combat(&rs_ctx, &attack_reduction_only_template));
    assert!(!is_dominated_in_combat(&block_ctx, &attack_reduction_only_template));
    assert!(is_dominated_in_combat(&attack_ctx, &attack_reduction_only_template));
    assert!(!is_dominated_in_combat(&assign_ctx, &attack_reduction_only_template));
    assert!(!is_dominated_in_combat(&attack_ctx, &attack_and_armor_template));

    assert!(is_dominated_in_combat(&rs_ctx, &peaceful_action));
    assert!(is_dominated_in_combat(&block_ctx, &peaceful_action));
    assert!(is_dominated_in_combat(&rs_ctx, &discard_for_melee_attack));
    assert!(is_dominated_in_combat(&block_ctx, &discard_for_melee_attack));
    assert!(!is_dominated_in_combat(&attack_ctx, &discard_for_melee_attack));

    // Modifiers unlock InfluenceCardsInCombat (RS/Block only) and melee-to-siege (RS).
    add_player_modifier(
        &mut state,
        MOD_INFLUENCE_COMBAT,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::InfluenceCardsInCombat,
        },
    );
    add_player_modifier(&mut state, MOD_ADD_SIEGE, ModifierEffect::AddSiegeToAttacks);
    let rs_mod_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::RangedSiege);
    let block_mod_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::Block);
    let attack_mod_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::Attack);
    assert!(!is_dominated_in_combat(&rs_mod_ctx, &peaceful_action));
    assert!(!is_dominated_in_combat(&block_mod_ctx, &peaceful_action));
    assert!(is_dominated_in_combat(&attack_mod_ctx, &peaceful_action));
    assert!(!is_dominated_in_combat(&rs_mod_ctx, &discard_for_melee_attack));

    // Cumbersome enemy unlocks Move-bearing DiscardCost and DiscardForBonus in Block only.
    let (cumb_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_ZOMBIE_HORDE]);
    let cumb_block_ctx =
        CombatPlayabilityContext::from_state(&cumb_state, 0, CombatPhase::Block);
    let cumb_attack_ctx =
        CombatPlayabilityContext::from_state(&cumb_state, 0, CombatPhase::Attack);
    assert!(!is_dominated_in_combat(&cumb_block_ctx, &discard_cost_move));
    assert!(!is_dominated_in_combat(&cumb_block_ctx, &discard_for_bonus_move_inf));
    assert!(is_dominated_in_combat(&cumb_attack_ctx, &discard_cost_move));
    assert!(is_dominated_in_combat(&cumb_attack_ctx, &discard_for_bonus_move_inf));
}

#[test]
fn combat_state_dependent_rules_toggle_domination_and_sideways() {
    use mk_types::modifier::{ModifierEffect, RuleOverride};

    const MOD_MOVE_COMBAT: &str = "mod_move_combat";
    const MOD_INF_COMBAT: &str = "mod_inf_combat";
    const MOD_COLDFIRE: &str = "mod_coldfire";
    const MOD_WOUNDS_SIDEWAYS: &str = "mod_wounds_sideways";

    // 1. Cumbersome enemy unlocks move cards in Block phase.
    let (mut state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let legal_no_cumb = enumerate_legal_actions(&state, 0);
    assert!(!legal_no_cumb.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    }));

    let (mut cumb_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_ZOMBIE_HORDE]);
    cumb_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let legal_cumb = enumerate_legal_actions(&cumb_state, 0);
    assert!(legal_cumb.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    }));

    // 2. MoveCardsInCombat and InfluenceCardsInCombat each independently unlock their own card
    //    in RangedSiege & Block (leaving the other pruned), and neither unlocks either card in Attack.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let (mut move_only_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
        move_only_state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_PROMISE)];
        move_only_state.combat.as_mut().unwrap().phase = phase;
        add_player_modifier(
            &mut move_only_state,
            MOD_MOVE_COMBAT,
            ModifierEffect::RuleOverride {
                rule: RuleOverride::MoveCardsInCombat,
            },
        );
        let move_legal = enumerate_legal_actions(&move_only_state, 0);
        assert!(move_legal.actions.iter().any(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        }));
        assert!(!move_legal.actions.iter().any(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE)
        }));

        let (mut inf_only_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
        inf_only_state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_PROMISE)];
        inf_only_state.combat.as_mut().unwrap().phase = phase;
        add_player_modifier(
            &mut inf_only_state,
            MOD_INF_COMBAT,
            ModifierEffect::RuleOverride {
                rule: RuleOverride::InfluenceCardsInCombat,
            },
        );
        let inf_legal = enumerate_legal_actions(&inf_only_state, 0);
        assert!(!inf_legal.actions.iter().any(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        }));
        assert!(inf_legal.actions.iter().any(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE)
        }));
    }

    let (mut attack_override_state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    attack_override_state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_PROMISE)];
    attack_override_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    add_player_modifier(
        &mut attack_override_state,
        MOD_MOVE_COMBAT,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::MoveCardsInCombat,
        },
    );
    add_player_modifier(
        &mut attack_override_state,
        MOD_INF_COMBAT,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::InfluenceCardsInCombat,
        },
    );
    let attack_legal = enumerate_legal_actions(&attack_override_state, 0);
    assert!(!attack_legal.actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. }
                if card_id.as_str() == CARD_MARCH || card_id.as_str() == CARD_PROMISE
        )
    }));

    // 3. TransformAttacksColdFire unlocks melee basic/powered AND sideways Attack in RangedSiege.
    let (mut state, _undo) = setup_card_combat(CARD_RAGE, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    push_mana_token(&mut state, ManaColor::Red);
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    assert!(card_actions_only(&enumerate_legal_actions(&state, 0).actions).is_empty());
    add_player_modifier(&mut state, MOD_COLDFIRE, ModifierEffect::TransformAttacksColdFire);
    assert_eq!(
        card_actions_only(&enumerate_legal_actions(&state, 0).actions),
        vec![
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_RAGE),
            },
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_RAGE),
                mana_color: Some(BasicManaColor::Red),
            },
            LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_RAGE),
                sideways_as: SidewaysAs::Attack,
            },
        ]
    );

    // 4. WoundsPlayableSideways enables sideways wounds in both normal and combat (never basic/powered).
    //    Give SidewaysValue(for_wounds: true) up front and mark a card already played in normal mode
    //    so neither zero sideways value nor hand_is_all_wounds masks the WoundsPlayableSideways check.
    const MOD_WOUND_SIDEWAYS_VAL: &str = "mod_wound_sideways_val";
    let wound_sideways_val = ModifierEffect::SidewaysValue {
        new_value: 2,
        for_wounds: true,
        condition: None,
        mana_color: None,
        for_card_types: vec![],
        activation_group: None,
    };

    let mut normal_wound_state = setup_game(vec![mk_data::cards::CARD_WOUND]);
    normal_wound_state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    add_player_modifier(
        &mut normal_wound_state,
        MOD_WOUND_SIDEWAYS_VAL,
        wound_sideways_val.clone(),
    );
    assert!(card_actions_only(&enumerate_legal_actions(&normal_wound_state, 0).actions).is_empty());
    add_player_modifier(
        &mut normal_wound_state,
        MOD_WOUNDS_SIDEWAYS,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::WoundsPlayableSideways,
        },
    );
    assert_eq!(
        card_actions_only(&enumerate_legal_actions(&normal_wound_state, 0).actions),
        vec![LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(mk_data::cards::CARD_WOUND),
            sideways_as: SidewaysAs::Move,
        }]
    );

    let (mut combat_wound_state, _undo) =
        setup_card_combat(mk_data::cards::CARD_WOUND, &[ENEMY_PROWLERS]);
    combat_wound_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    add_player_modifier(
        &mut combat_wound_state,
        MOD_WOUND_SIDEWAYS_VAL,
        wound_sideways_val,
    );
    assert!(card_actions_only(&enumerate_legal_actions(&combat_wound_state, 0).actions).is_empty());
    add_player_modifier(
        &mut combat_wound_state,
        MOD_WOUNDS_SIDEWAYS,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::WoundsPlayableSideways,
        },
    );
    assert_eq!(
        card_actions_only(&enumerate_legal_actions(&combat_wound_state, 0).actions),
        vec![LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(mk_data::cards::CARD_WOUND),
            sideways_as: SidewaysAs::Block,
        }]
    );

    // 5. IS_TIME_BENT_TURN blocks Space Bending powered in BOTH normal and combat turns.
    let mut normal_sb = setup_game(vec![CARD_SPACE_BENDING]);
    give_strong_spell_mana(&mut normal_sb, ManaColor::Blue);
    assert!(enumerate_legal_actions(&normal_sb, 0).actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    }));
    normal_sb.players[0].flags.insert(PlayerFlags::IS_TIME_BENT_TURN);
    assert!(!enumerate_legal_actions(&normal_sb, 0).actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    }));

    let (mut combat_sb, _undo) = setup_card_combat(CARD_SPACE_BENDING, &[ENEMY_PROWLERS]);
    give_strong_spell_mana(&mut combat_sb, ManaColor::Blue);
    combat_sb.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(enumerate_legal_actions(&combat_sb, 0).actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    }));
    combat_sb.players[0].flags.insert(PlayerFlags::IS_TIME_BENT_TURN);
    assert!(!enumerate_legal_actions(&combat_sb, 0).actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    }));
}

#[test]
fn normal_turn_card_enumeration_pins_order_multiplicity_mana_and_hand_indices() {

    let mut state = setup_game(vec![
        CARD_MARCH,
        CARD_PROMISE,
        CARD_GOLDYX_CRYSTAL_JOY,
        CARD_ENDLESS_GEM_POUCH,
        CARD_HORN_OF_WRATH,
        CARD_MARCH,
        mk_data::cards::CARD_WOUND,
    ]);
    state.source.dice.clear();
    // Red + Green + White tokens: Crystal Joy is Blue-only so it emits no powered actions;
    // March affords Green; Promise affords White; Endless Gem Pouch is Free; Horn of Wrath is combat-only.
    push_mana_token(&mut state, ManaColor::Red);
    push_mana_token(&mut state, ManaColor::Green);
    push_mana_token(&mut state, ManaColor::White);

    // 1. Exploring (not interacting): exact Basic -> Powered -> Sideways(Move) order with duplicate indices 0 & 5.
    let normal_actions = card_actions_only(&enumerate_legal_actions(&state, 0).actions);
    assert_eq!(
        normal_actions,
        vec![
            LegalAction::PlayCardBasic { hand_index: 0, card_id: CardId::from(CARD_MARCH) },
            LegalAction::PlayCardBasic { hand_index: 2, card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY) },
            LegalAction::PlayCardBasic { hand_index: 3, card_id: CardId::from(CARD_ENDLESS_GEM_POUCH) },
            LegalAction::PlayCardBasic { hand_index: 5, card_id: CardId::from(CARD_MARCH) },
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
                mana_color: Some(BasicManaColor::Green),
            },
            LegalAction::PlayCardPowered {
                hand_index: 3,
                card_id: CardId::from(CARD_ENDLESS_GEM_POUCH),
                mana_color: None,
            },
            LegalAction::PlayCardPowered {
                hand_index: 5,
                card_id: CardId::from(CARD_MARCH),
                mana_color: Some(BasicManaColor::Green),
            },
            LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
                sideways_as: SidewaysAs::Move,
            },
            LegalAction::PlayCardSideways {
                hand_index: 1,
                card_id: CardId::from(CARD_PROMISE),
                sideways_as: SidewaysAs::Move,
            },
            LegalAction::PlayCardSideways {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                sideways_as: SidewaysAs::Move,
            },
            LegalAction::PlayCardSideways {
                hand_index: 3,
                card_id: CardId::from(CARD_ENDLESS_GEM_POUCH),
                sideways_as: SidewaysAs::Move,
            },
            LegalAction::PlayCardSideways {
                hand_index: 4,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                sideways_as: SidewaysAs::Move,
            },
            LegalAction::PlayCardSideways {
                hand_index: 5,
                card_id: CardId::from(CARD_MARCH),
                sideways_as: SidewaysAs::Move,
            },
        ]
    );

    // 2. Interacting at site: March pruned, Promise enabled, sideways switches to Influence.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let interacting_actions = card_actions_only(&enumerate_legal_actions(&state, 0).actions);
    assert_eq!(
        interacting_actions,
        vec![
            LegalAction::PlayCardBasic { hand_index: 1, card_id: CardId::from(CARD_PROMISE) },
            LegalAction::PlayCardBasic { hand_index: 2, card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY) },
            LegalAction::PlayCardBasic { hand_index: 3, card_id: CardId::from(CARD_ENDLESS_GEM_POUCH) },
            LegalAction::PlayCardPowered {
                hand_index: 1,
                card_id: CardId::from(CARD_PROMISE),
                mana_color: Some(BasicManaColor::White),
            },
            LegalAction::PlayCardPowered {
                hand_index: 3,
                card_id: CardId::from(CARD_ENDLESS_GEM_POUCH),
                mana_color: None,
            },
            LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
                sideways_as: SidewaysAs::Influence,
            },
            LegalAction::PlayCardSideways {
                hand_index: 1,
                card_id: CardId::from(CARD_PROMISE),
                sideways_as: SidewaysAs::Influence,
            },
            LegalAction::PlayCardSideways {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                sideways_as: SidewaysAs::Influence,
            },
            LegalAction::PlayCardSideways {
                hand_index: 3,
                card_id: CardId::from(CARD_ENDLESS_GEM_POUCH),
                sideways_as: SidewaysAs::Influence,
            },
            LegalAction::PlayCardSideways {
                hand_index: 4,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                sideways_as: SidewaysAs::Influence,
            },
            LegalAction::PlayCardSideways {
                hand_index: 5,
                card_id: CardId::from(CARD_MARCH),
                sideways_as: SidewaysAs::Influence,
            },
        ]
    );
}

#[test]
fn combat_phases_card_enumeration_pins_order_multiplicity_mana_and_hand_indices() {
    use mk_types::modifier::ModifierEffect;

    const MOD_ADD_SIEGE: &str = "mod_add_siege";

    let build_combat_state = |enemy: &str, phase: CombatPhase| {
        let (mut state, _undo) = setup_card_combat(CARD_SWIFTNESS, &[enemy]);
        state.players[0].hand = vec![
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_DETERMINATION),
            CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
            CardId::from(CARD_HORN_OF_WRATH),
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(mk_data::cards::CARD_WOUND),
        ];
        state.source.dice.clear();
        // Blue + White tokens: Determination powered (Blue), Swiftness powered (White),
        // Crystal Joy is Blue-only (emits [Blue]), Horn of Wrath is Free.
        push_mana_token(&mut state, ManaColor::Blue);
        push_mana_token(&mut state, ManaColor::White);
        state.combat.as_mut().unwrap().phase = phase;
        state
    };

    // 1. RangedSiege (no attack conversion): only Ranged/Siege/Resource basic+powered, no sideways, no healing.
    let rs_state = build_combat_state(ENEMY_PROWLERS, CombatPhase::RangedSiege);
    assert_eq!(
        card_actions_only(&enumerate_legal_actions(&rs_state, 0).actions),
        vec![
            LegalAction::PlayCardBasic { hand_index: 2, card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY) },
            LegalAction::PlayCardBasic { hand_index: 3, card_id: CardId::from(CARD_HORN_OF_WRATH) },
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_SWIFTNESS),
                mana_color: Some(BasicManaColor::White),
            },
            LegalAction::PlayCardPowered {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                mana_color: Some(BasicManaColor::Blue),
            },
            LegalAction::PlayCardPowered {
                hand_index: 3,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                mana_color: None,
            },
            LegalAction::PlayCardPowered {
                hand_index: 5,
                card_id: CardId::from(CARD_SWIFTNESS),
                mana_color: Some(BasicManaColor::White),
            },
        ]
    );

    // 2. RangedSiege WITH AddSiegeToAttacks: Determination basic (melee option) + sideways Attack unlocked.
    let mut rs_conv_state = build_combat_state(ENEMY_PROWLERS, CombatPhase::RangedSiege);
    add_player_modifier(&mut rs_conv_state, MOD_ADD_SIEGE, ModifierEffect::AddSiegeToAttacks);
    assert_eq!(
        card_actions_only(&enumerate_legal_actions(&rs_conv_state, 0).actions),
        vec![
            LegalAction::PlayCardBasic { hand_index: 1, card_id: CardId::from(CARD_DETERMINATION) },
            LegalAction::PlayCardBasic { hand_index: 2, card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY) },
            LegalAction::PlayCardBasic { hand_index: 3, card_id: CardId::from(CARD_HORN_OF_WRATH) },
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_SWIFTNESS),
                mana_color: Some(BasicManaColor::White),
            },
            LegalAction::PlayCardPowered {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                mana_color: Some(BasicManaColor::Blue),
            },
            LegalAction::PlayCardPowered {
                hand_index: 3,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                mana_color: None,
            },
            LegalAction::PlayCardPowered {
                hand_index: 5,
                card_id: CardId::from(CARD_SWIFTNESS),
                mana_color: Some(BasicManaColor::White),
            },
            LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_SWIFTNESS),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 1,
                card_id: CardId::from(CARD_DETERMINATION),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 3,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 4,
                card_id: CardId::from(CARD_TRANQUILITY),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 5,
                card_id: CardId::from(CARD_SWIFTNESS),
                sideways_as: SidewaysAs::Attack,
            },
        ]
    );

    // 3. Block (with Cumbersome enemy): Swiftness basic Move unlocked at indices 0 & 5,
    //    Determination basic+powered unlocked, Swiftness powered Ranged and Horn of Wrath
    //    basic/powered pruned, sideways Block emitted.
    let block_cumb_state = build_combat_state(ENEMY_ZOMBIE_HORDE, CombatPhase::Block);
    assert_eq!(
        card_actions_only(&enumerate_legal_actions(&block_cumb_state, 0).actions),
        vec![
            LegalAction::PlayCardBasic { hand_index: 0, card_id: CardId::from(CARD_SWIFTNESS) },
            LegalAction::PlayCardBasic { hand_index: 1, card_id: CardId::from(CARD_DETERMINATION) },
            LegalAction::PlayCardBasic { hand_index: 2, card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY) },
            LegalAction::PlayCardBasic { hand_index: 5, card_id: CardId::from(CARD_SWIFTNESS) },
            LegalAction::PlayCardPowered {
                hand_index: 1,
                card_id: CardId::from(CARD_DETERMINATION),
                mana_color: Some(BasicManaColor::Blue),
            },
            LegalAction::PlayCardPowered {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                mana_color: Some(BasicManaColor::Blue),
            },
            LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_SWIFTNESS),
                sideways_as: SidewaysAs::Block,
            },
            LegalAction::PlayCardSideways {
                hand_index: 1,
                card_id: CardId::from(CARD_DETERMINATION),
                sideways_as: SidewaysAs::Block,
            },
            LegalAction::PlayCardSideways {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                sideways_as: SidewaysAs::Block,
            },
            LegalAction::PlayCardSideways {
                hand_index: 3,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                sideways_as: SidewaysAs::Block,
            },
            LegalAction::PlayCardSideways {
                hand_index: 4,
                card_id: CardId::from(CARD_TRANQUILITY),
                sideways_as: SidewaysAs::Block,
            },
            LegalAction::PlayCardSideways {
                hand_index: 5,
                card_id: CardId::from(CARD_SWIFTNESS),
                sideways_as: SidewaysAs::Block,
            },
        ]
    );

    // 4. Attack: Determination basic (melee option) enabled, Determination powered (Block) pruned,
    //    Swiftness basic (Move) pruned, Swiftness powered (Ranged) enabled at indices 0 & 5, sideways Attack emitted.
    let attack_state = build_combat_state(ENEMY_PROWLERS, CombatPhase::Attack);
    assert_eq!(
        card_actions_only(&enumerate_legal_actions(&attack_state, 0).actions),
        vec![
            LegalAction::PlayCardBasic { hand_index: 1, card_id: CardId::from(CARD_DETERMINATION) },
            LegalAction::PlayCardBasic { hand_index: 2, card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY) },
            LegalAction::PlayCardBasic { hand_index: 3, card_id: CardId::from(CARD_HORN_OF_WRATH) },
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_SWIFTNESS),
                mana_color: Some(BasicManaColor::White),
            },
            LegalAction::PlayCardPowered {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                mana_color: Some(BasicManaColor::Blue),
            },
            LegalAction::PlayCardPowered {
                hand_index: 3,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                mana_color: None,
            },
            LegalAction::PlayCardPowered {
                hand_index: 5,
                card_id: CardId::from(CARD_SWIFTNESS),
                mana_color: Some(BasicManaColor::White),
            },
            LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_SWIFTNESS),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 1,
                card_id: CardId::from(CARD_DETERMINATION),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 2,
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 3,
                card_id: CardId::from(CARD_HORN_OF_WRATH),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 4,
                card_id: CardId::from(CARD_TRANQUILITY),
                sideways_as: SidewaysAs::Attack,
            },
            LegalAction::PlayCardSideways {
                hand_index: 5,
                card_id: CardId::from(CARD_SWIFTNESS),
                sideways_as: SidewaysAs::Attack,
            },
        ]
    );

    // 5. AssignDamage: no card actions enumerated.
    let assign_state = build_combat_state(ENEMY_PROWLERS, CombatPhase::AssignDamage);
    assert!(card_actions_only(&enumerate_legal_actions(&assign_state, 0).actions).is_empty());
}

// =============================================================================
// Expose vs. fortified + arcane immune enemies (#833)
// =============================================================================

fn expose_playability(state: &GameState, player_idx: usize, undo: &UndoStack) -> (bool, bool) {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let has_basic = legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_EXPOSE)
    });
    let has_powered = legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_EXPOSE)
    });
    (has_basic, has_powered)
}

#[test]
fn expose_unplayable_when_all_enemies_fortified_and_arcane_immune() {
    let (mut state, mut undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut state, ManaColor::White);

    let (has_basic, has_powered) = expose_playability(&state, 0, &undo);
    assert!(
        !has_basic,
        "Expose basic must not be playable in RangedSiege when all enemies are fortified and arcane immune"
    );
    assert!(
        !has_powered,
        "Mass Expose powered must not be playable in RangedSiege when all enemies are fortified and arcane immune"
    );

    // Checked action pipeline must reject forged plays of both modes.
    let epoch = state.action_epoch;
    let forged_basic = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_EXPOSE),
    };
    assert!(matches!(
        crate::action_pipeline::apply_checked_action(&mut state, &mut undo, 0, &forged_basic, epoch),
        Err(crate::action_pipeline::CheckedApplyError::ActionNotLegal)
    ));
    let forged_powered = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_EXPOSE),
        mana_color: Some(BasicManaColor::White),
    };
    assert!(matches!(
        crate::action_pipeline::apply_checked_action(&mut state, &mut undo, 0, &forged_powered, epoch),
        Err(crate::action_pipeline::CheckedApplyError::ActionNotLegal)
    ));
}

#[test]
fn expose_playable_when_fortified_enemy_lacks_arcane_immunity() {
    // Printed Fortified without ArcaneImmunity (Earth Elemental).
    let (mut printed_state, printed_undo) =
        setup_card_combat(CARD_EXPOSE, &[ENEMY_EARTH_ELEMENTAL]);
    give_strong_spell_mana(&mut printed_state, ManaColor::White);
    let (printed_basic, printed_powered) = expose_playability(&printed_state, 0, &printed_undo);
    assert!(printed_basic, "Expose basic should strip printed Fortified");
    assert!(printed_powered, "Mass Expose powered should strip printed Fortified");

    // Site-level Single fortification without printed Fortified or ArcaneImmunity (Prowlers at fortified site).
    let (mut site_state, site_undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_PROWLERS]);
    site_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut site_state, ManaColor::White);
    let (site_basic, site_powered) = expose_playability(&site_state, 0, &site_undo);
    assert!(site_basic, "Expose basic should strip site-level Single fortification");
    assert!(site_powered, "Mass Expose powered should strip site-level Single fortification");

    // Double-fortified (printed Fortified + fortified site) without ArcaneImmunity (Diggers at fortified site).
    let (mut double_state, double_undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_DIGGERS]);
    double_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut double_state, ManaColor::White);
    let (double_basic, double_powered) = expose_playability(&double_state, 0, &double_undo);
    assert!(double_basic, "Expose basic should strip printed Fortified on non-AI Diggers");
    assert!(double_powered, "Mass Expose powered should strip Fortified on non-AI Diggers");
}

#[test]
fn expose_playable_when_any_enemy_is_not_fortified_or_arcane_immune() {
    // Scenario 1/3 (mixed): site-fortified ArcaneImmunity (Shadow) alongside site-fortified non-AI (Prowlers)
    // -> Expose can strip Prowlers' site fortification.
    let (mut mixed_state, mixed_undo) =
        setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW, ENEMY_PROWLERS]);
    mixed_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut mixed_state, ManaColor::White);
    let (mixed_basic, mixed_powered) = expose_playability(&mixed_state, 0, &mixed_undo);
    assert!(mixed_basic);
    assert!(mixed_powered);

    // Scenario 3 (all AI, at least one unfortified): fortified Shadow + unfortified Grim Legionnaries at fortified site.
    let (mut ai_mixed_state, ai_mixed_undo) =
        setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW, ENEMY_GRIM_LEGIONNARIES]);
    ai_mixed_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut ai_mixed_state, ManaColor::White);
    let (ai_mixed_basic, ai_mixed_powered) = expose_playability(&ai_mixed_state, 0, &ai_mixed_undo);
    assert!(ai_mixed_basic, "Ranged Attack hits unfortified Grim Legionnaries");
    assert!(ai_mixed_powered, "Mass Expose Ranged Attack hits unfortified Grim Legionnaries");

    // Scenario 4: all enemies ArcaneImmunity, none fortified -> Ranged Attack works normally.
    let (mut unfortified_ai_state, unfortified_ai_undo) =
        setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW]);
    give_strong_spell_mana(&mut unfortified_ai_state, ManaColor::White);
    let (ai_basic, ai_powered) = expose_playability(&unfortified_ai_state, 0, &unfortified_ai_undo);
    assert!(ai_basic);
    assert!(ai_powered);
}

#[test]
fn expose_respects_unfortified_and_rampagers_at_fortified_site() {
    // Grim Legionnaries have Unfortified + ArcaneImmunity, so they are NOT fortified at a Keep.
    let (mut grim_state, grim_undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_GRIM_LEGIONNARIES]);
    grim_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut grim_state, ManaColor::White);
    let (grim_basic, grim_powered) = expose_playability(&grim_state, 0, &grim_undo);
    assert!(grim_basic, "Grim Legionnaries are Unfortified even at fortified site");
    assert!(grim_powered, "Mass Expose should be playable against Unfortified Grim Legionnaries");

    // Shadow garrison (is_required_for_conquest = true) + provoked Blood Demon rampager
    // (is_required_for_conquest = false) during Keep assault: rampager is not fortified.
    let (mut assault_state, assault_undo) =
        setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW, ENEMY_BLOOD_DEMON]);
    {
        let combat = assault_state.combat.as_mut().unwrap();
        combat.is_at_fortified_site = true;
        combat.assault_origin = Some(mk_types::hex::HexCoord::new(0, 0));
        combat.enemies[0].is_required_for_conquest = true;
        combat.enemies[1].is_required_for_conquest = false;
    }
    give_strong_spell_mana(&mut assault_state, ManaColor::White);
    let (assault_basic, assault_powered) = expose_playability(&assault_state, 0, &assault_undo);
    assert!(assault_basic, "Ranged Attack can target unfortified provoked rampager");
    assert!(assault_powered, "Mass Expose Ranged Attack can target unfortified provoked rampager");

    // Shadow alone as required garrison during Keep assault -> both rejected.
    let (mut garrison_only, garrison_undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW]);
    {
        let combat = garrison_only.combat.as_mut().unwrap();
        combat.is_at_fortified_site = true;
        combat.assault_origin = Some(mk_types::hex::HexCoord::new(0, 0));
        combat.enemies[0].is_required_for_conquest = true;
    }
    give_strong_spell_mana(&mut garrison_only, ManaColor::White);
    let (garrison_basic, garrison_powered) = expose_playability(&garrison_only, 0, &garrison_undo);
    assert!(!garrison_basic);
    assert!(!garrison_powered);
}

#[test]
fn expose_ignores_defeated_and_unassigned_cooperative_enemies() {
    // Defeated Diggers alongside undefeated fortified Shadow -> Expose must not be playable.
    let (mut defeated_state, defeated_undo) =
        setup_card_combat(CARD_EXPOSE, &[ENEMY_DIGGERS, ENEMY_SHADOW]);
    {
        let combat = defeated_state.combat.as_mut().unwrap();
        combat.is_at_fortified_site = true;
        combat.enemies[0].is_defeated = true;
    }
    give_strong_spell_mana(&mut defeated_state, ManaColor::White);
    let (def_basic, def_powered) = expose_playability(&defeated_state, 0, &defeated_undo);
    assert!(!def_basic, "defeated non-AI enemy must not enable Expose");
    assert!(!def_powered, "defeated non-AI enemy must not enable Mass Expose");

    // Cooperative assault: Player 0 faces only Shadow, Player 1 faces Diggers at fortified site.
    let mut coop_state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    coop_state.round_phase = RoundPhase::PlayerTurns;
    coop_state.time_of_day = TimeOfDay::Night;
    coop_state.source.dice.clear();
    for p in 0..2 {
        coop_state.players[p].hand = vec![CardId::from(CARD_EXPOSE)];
        for color in [ManaColor::White, ManaColor::Black] {
            coop_state.players[p].pure_mana.push(ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
        }
    }
    let tokens = vec![
        EnemyTokenId::from(format!("{ENEMY_SHADOW}_1")),
        EnemyTokenId::from(format!("{ENEMY_DIGGERS}_1")),
    ];
    crate::combat::execute_enter_combat(
        &mut coop_state,
        0,
        &tokens,
        true,
        None,
        Default::default(),
    )
    .unwrap();
    {
        let combat = coop_state.combat.as_mut().unwrap();
        let mut assignments = std::collections::BTreeMap::new();
        assignments.insert(
            coop_state.players[0].id.as_str().to_string(),
            vec![combat.enemies[0].instance_id.as_str().to_string()],
        );
        assignments.insert(
            coop_state.players[1].id.as_str().to_string(),
            vec![combat.enemies[1].instance_id.as_str().to_string()],
        );
        combat.enemy_assignments = Some(assignments);
    }

    let coop_undo = UndoStack::new();
    let p0_turn_idx = coop_state
        .turn_order
        .iter()
        .position(|id| *id == coop_state.players[0].id)
        .unwrap() as u32;
    coop_state.current_player_index = p0_turn_idx;
    let (p0_basic, p0_powered) = expose_playability(&coop_state, 0, &coop_undo);
    assert!(!p0_basic, "Player 0 only faces fortified Shadow");
    assert!(!p0_powered, "Player 0 only faces fortified Shadow");

    let p1_turn_idx = coop_state
        .turn_order
        .iter()
        .position(|id| *id == coop_state.players[1].id)
        .unwrap() as u32;
    coop_state.current_player_index = p1_turn_idx;
    let (p1_basic, p1_powered) = expose_playability(&coop_state, 1, &coop_undo);
    assert!(p1_basic, "Player 1 faces non-AI Diggers");
    assert!(p1_powered, "Player 1 faces non-AI Diggers");
}

#[test]
fn expose_phase_distinction_ranged_siege_vs_block_vs_attack() {
    let (mut state, undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut state, ManaColor::White);

    // Block against fortified + AI: unplayable.
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let (block_basic, block_powered) = expose_playability(&state, 0, &undo);
    assert!(!block_basic, "Expose basic useless in Block vs ArcaneImmunity");
    assert!(!block_powered, "Mass Expose useless in Block vs ArcaneImmunity");

    // Block against unfortified + AI: still unplayable (Ranged Attack invalid in Block, strip blocked).
    state.combat.as_mut().unwrap().is_at_fortified_site = false;
    let (unfort_block_basic, unfort_block_powered) = expose_playability(&state, 0, &undo);
    assert!(!unfort_block_basic);
    assert!(!unfort_block_powered);

    // Attack against fortified + AI: playable (Ranged Attack applies in Attack phase).
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let (atk_basic, atk_powered) = expose_playability(&state, 0, &undo);
    assert!(atk_basic, "Expose basic Ranged Attack 2 applies in Attack phase");
    assert!(atk_powered, "Mass Expose Ranged Attack 3 applies in Attack phase");

    // Block against non-AI (Ice Mages): Expose basic remains playable.
    let (mut ice_state, ice_undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_ICE_MAGES]);
    ice_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    give_strong_spell_mana(&mut ice_state, ManaColor::White);
    let (ice_basic, ice_powered) = expose_playability(&ice_state, 0, &ice_undo);
    assert!(ice_basic, "Expose basic remains playable in Block vs Ice Mages");
    assert!(ice_powered, "Mass Expose remains playable in Block vs Ice Mages");
}

#[test]
fn standalone_ranged_and_sword_of_justice_not_pruned_by_fortified_arcane_immune() {
    let (mut state, undo) = setup_card_combat(CARD_SWIFTNESS, &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    state.players[0].hand.push(CardId::from(CARD_SWORD_OF_JUSTICE));
    give_strong_spell_mana(&mut state, ManaColor::White);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_swiftness_ranged = legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS)
    });
    let has_sword_powered = legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWORD_OF_JUSTICE)
    });
    assert!(
        has_swiftness_ranged,
        "Standalone Ranged Attack cards must remain playable against fortified enemies"
    );
    assert!(
        has_sword_powered,
        "Sword of Justice powered (DoublePhysicalAttacks + RemovePhysicalResistance) must remain playable"
    );
}

#[test]
fn magic_talent_gates_expose_offer_against_fortified_arcane_immune() {
    let (mut state, undo) = setup_card_combat(CARD_MAGIC_TALENT, &[ENEMY_SHADOW]);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    state.offers.spells = vec![CardId::from(CARD_EXPOSE)];
    state.players[0].hand.push(CardId::from(CARD_SWIFTNESS)); // White card to discard for White spell
    give_strong_spell_mana(&mut state, ManaColor::White);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_magic_talent = legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAGIC_TALENT)
    });
    assert!(
        !has_magic_talent,
        "Magic Talent basic must not offer Expose against fortified ArcaneImmunity enemy"
    );

    // Against non-AI Diggers at fortified site, Magic Talent basic can cast Expose from offer.
    let (mut diggers_state, diggers_undo) = setup_card_combat(CARD_MAGIC_TALENT, &[ENEMY_DIGGERS]);
    diggers_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    diggers_state.offers.spells = vec![CardId::from(CARD_EXPOSE)];
    diggers_state.players[0].hand.push(CardId::from(CARD_SWIFTNESS));
    give_strong_spell_mana(&mut diggers_state, ManaColor::White);

    let diggers_legal = enumerate_legal_actions_with_undo(&diggers_state, 0, &diggers_undo);
    let diggers_has_magic_talent = diggers_legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAGIC_TALENT)
    });
    assert!(
        diggers_has_magic_talent,
        "Magic Talent basic should offer Expose against non-AI enemy at fortified site"
    );
}

#[test]
fn expose_playable_in_ranged_siege_with_ranged_to_siege_modifiers() {
    // Fortified Shadow (Fortification::Single + ArcaneImmunity):
    // 1. AddSiegeToAttacks allows Expose's Ranged Attack to hit via Siege (hand + Magic Talent).
    for (label, modifier) in [
        ("AddSiegeToAttacks", ModifierEffect::AddSiegeToAttacks),
        ("BowAttackTransformation", ModifierEffect::BowAttackTransformation),
    ] {
        let (mut state, undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW]);
        state.combat.as_mut().unwrap().is_at_fortified_site = true;
        give_strong_spell_mana(&mut state, ManaColor::White);
        add_player_modifier(&mut state, "mod_ranged_siege", modifier.clone());

        let (basic, powered) = expose_playability(&state, 0, &undo);
        assert!(basic, "{label}: Expose basic must be playable vs single-fortified Shadow");
        assert!(powered, "{label}: Mass Expose powered must be playable vs single-fortified Shadow");

        let (mut mt_state, mt_undo) = setup_card_combat(CARD_MAGIC_TALENT, &[ENEMY_SHADOW]);
        mt_state.combat.as_mut().unwrap().is_at_fortified_site = true;
        mt_state.offers.spells = vec![CardId::from(CARD_EXPOSE)];
        mt_state.players[0].hand.push(CardId::from(CARD_SWIFTNESS));
        give_strong_spell_mana(&mut mt_state, ManaColor::White);
        add_player_modifier(&mut mt_state, "mod_ranged_siege_mt", modifier);

        let mt_legal = enumerate_legal_actions_with_undo(&mt_state, 0, &mt_undo);
        let has_mt = mt_legal.actions.iter().any(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAGIC_TALENT)
        });
        assert!(has_mt, "{label}: Magic Talent basic should offer Expose vs single-fortified Shadow");
    }

    // 2. BowAttackTransformation must NOT unlock Melee cards or sideways Attack in RangedSiege.
    let (mut bow_melee_state, bow_melee_undo) = setup_card_combat(CARD_RAGE, &[ENEMY_SHADOW]);
    bow_melee_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    add_player_modifier(
        &mut bow_melee_state,
        "mod_bow_only",
        ModifierEffect::BowAttackTransformation,
    );
    let bow_legal = enumerate_legal_actions_with_undo(&bow_melee_state, 0, &bow_melee_undo);
    assert!(
        !bow_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE
        )),
        "BowAttackTransformation must not unlock Melee cards in RangedSiege"
    );
    assert!(
        !bow_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Attack, .. }
        )),
        "BowAttackTransformation must not unlock sideways Attack in RangedSiege"
    );

    // 3. TransformAttacksColdFire alone does NOT convert Ranged to Siege, so Expose stays pruned.
    let (mut cf_state, cf_undo) = setup_card_combat(CARD_EXPOSE, &[ENEMY_SHADOW]);
    cf_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    give_strong_spell_mana(&mut cf_state, ManaColor::White);
    add_player_modifier(&mut cf_state, "mod_coldfire", ModifierEffect::TransformAttacksColdFire);
    let (cf_basic, cf_powered) = expose_playability(&cf_state, 0, &cf_undo);
    assert!(!cf_basic, "TransformAttacksColdFire alone must not unlock Expose basic vs fortified AI");
    assert!(!cf_powered, "TransformAttacksColdFire alone must not unlock Mass Expose vs fortified AI");

    // 4. Fortification::Double rejects Siege (no base-game enemy combines printed Fortified + AI,
    //    so verify Fortification::Double.allows(CombatType::Siege) is false directly).
    assert!(!crate::combat_resolution::Fortification::Double.allows(CombatType::Siege));
}

#[test]
fn pending_choice_prunes_expose_against_fortified_arcane_immune_keeps_ranged() {
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    let expose_def = mk_data::cards::get_card(CARD_EXPOSE).unwrap();
    let standalone_ranged = CardEffect::GainAttack {
        amount: 3,
        combat_type: CombatType::Ranged,
        element: Element::Physical,
    };

    let choice_indices = |enemy_id: &str, expose_effect: &CardEffect| -> Vec<usize> {
        let (mut state, undo) = setup_card_combat(CARD_MARCH, &[enemy_id]);
        state.combat.as_mut().unwrap().is_at_fortified_site = true;
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![expose_effect.clone(), standalone_ranged.clone()],
            continuation: vec![],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .into_iter()
            .filter_map(|a| match a {
                LegalAction::ResolveChoice { choice_index } => Some(choice_index),
                _ => None,
            })
            .collect()
    };

    // Site-fortified ArcaneImmunity (Shadow): Expose basic and Mass Expose powered options
    // are pruned while standalone Ranged Attack (index 1) remains.
    assert_eq!(choice_indices(ENEMY_SHADOW, &expose_def.basic_effect), vec![1]);
    assert_eq!(choice_indices(ENEMY_SHADOW, &expose_def.powered_effect), vec![1]);

    // Control with non-immune enemy (site-fortified Prowlers): both options remain.
    assert_eq!(
        choice_indices(ENEMY_PROWLERS, &expose_def.basic_effect),
        vec![0, 1]
    );
    assert_eq!(
        choice_indices(ENEMY_PROWLERS, &expose_def.powered_effect),
        vec![0, 1]
    );
}

// =========================================================================
// Ultimate Edition dual-color Advanced Actions (PoweredBy::Either)
// =========================================================================

#[test]
fn ue_dual_color_cards_enumerate_both_printed_colors_only() {
    use mk_data::cards::{
        CARD_EXPLOSIVE_BOLT, CARD_POWER_OF_CRYSTALS, CARD_RUSH_OF_ADRENALINE,
    };
    use mk_types::enums::ALL_BASIC_MANA_COLORS;

    let cases: &[(&str, [BasicManaColor; 2])] = &[
        (CARD_POWER_OF_CRYSTALS, [BasicManaColor::Green, BasicManaColor::Blue]),
        (CARD_EXPLOSIVE_BOLT, [BasicManaColor::White, BasicManaColor::Red]),
        (CARD_RUSH_OF_ADRENALINE, [BasicManaColor::Red, BasicManaColor::Green]),
        (CARD_CHILLING_STARE, [BasicManaColor::Blue, BasicManaColor::White]),
    ];

    for &(card_id, [c1, c2]) in cases {
        let powered_colors = |tokens: &[BasicManaColor]| -> Vec<BasicManaColor> {
            let mut state = setup_game(vec![card_id]);
            state.source.dice.clear();
            for &color in tokens {
                state.players[0].pure_mana.push(ManaToken {
                    color: color.into(),
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                });
            }
            if card_id == CARD_EXPLOSIVE_BOLT || card_id == CARD_CHILLING_STARE {
                // Ensure combat/valid targets don't restrict enumeration for Explosive Bolt.
                let (combat_state, _) = setup_card_combat(card_id, &[ENEMY_PROWLERS]);
                state = combat_state;
                state.source.dice.clear();
                for &color in tokens {
                    state.players[0].pure_mana.push(ManaToken {
                        color: color.into(),
                        source: ManaTokenSource::Effect,
                        cannot_power_spells: false,
                    });
                }
            }
            let legal = enumerate_legal_actions(&state, 0);
            legal
                .actions
                .iter()
                .filter_map(|a| match a {
                    LegalAction::PlayCardPowered {
                        card_id: aid,
                        mana_color: Some(color),
                        ..
                    } if aid.as_str() == card_id => Some(*color),
                    _ => None,
                })
                .collect()
        };

        // Both printed colors available -> 2 actions in exact printed order.
        assert_eq!(
            powered_colors(&[c1, c2]),
            vec![c1, c2],
            "{card_id} must enumerate both {c1:?} and {c2:?}"
        );
        // Each individual printed color -> 1 action.
        assert_eq!(powered_colors(&[c1]), vec![c1], "{card_id} must accept {c1:?}");
        assert_eq!(powered_colors(&[c2]), vec![c2], "{card_id} must accept {c2:?}");
        // Only the other two basic colors -> 0 actions.
        let others: Vec<BasicManaColor> = ALL_BASIC_MANA_COLORS
            .into_iter()
            .filter(|&c| c != c1 && c != c2)
            .collect();
        assert_eq!(
            powered_colors(&others),
            Vec::<BasicManaColor>::new(),
            "{card_id} must reject non-printed colors {others:?}"
        );
    }
}

#[test]
fn explosive_bolt_gold_die_mana_source_select_resolves() {
    use mk_data::cards::CARD_EXPLOSIVE_BOLT;
    use mk_types::ids::SourceDieId;
    use mk_types::pending::ChoiceResolution;

    let (mut state, mut undo) = setup_card_combat(CARD_EXPLOSIVE_BOLT, &[ENEMY_PROWLERS]);
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.source.dice.push(SourceDie {
        id: SourceDieId::from("gold_0"),
        color: ManaColor::Gold,
        is_depleted: false,
        taken_by_player_id: None,
    });
    state.players[0].crystals.white = 1;

    let epoch = state.action_epoch;
    let play_white = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_EXPLOSIVE_BOLT),
        mana_color: Some(BasicManaColor::White),
    };
    crate::action_pipeline::apply_checked_action(&mut state, &mut undo, 0, &play_white, epoch)
        .expect("playing Explosive Bolt with White mana should succeed");

    let gold_choice_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaSourceSelect { payments, .. } => {
                assert_eq!(payments.len(), 2, "expected White crystal and Gold die options");
                payments
                    .iter()
                    .position(|p| p.colored_source().color() == ManaColor::Gold)
                    .expect("expected Gold die option in ManaSourceSelect")
            }
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected active choice, got {other:?}"),
    };

    let epoch = state.action_epoch;
    crate::action_pipeline::apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: gold_choice_idx,
        },
        epoch,
    )
    .expect("selecting Gold die for Either(White, Red) card must pass payment_is_available");

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].crystals.white, 1, "White crystal must remain unspent");
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
}

#[test]
fn explosive_bolt_invalid_color_forging_rejected_by_apply_checked_action() {
    use mk_data::cards::CARD_EXPLOSIVE_BOLT;
    use mk_types::pending::EffectMode;

    let (mut state, mut undo) = setup_card_combat(CARD_EXPLOSIVE_BOLT, &[ENEMY_PROWLERS]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let before = state.clone();
    let epoch = state.action_epoch;

    let forged = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_EXPLOSIVE_BOLT),
        mana_color: Some(BasicManaColor::Blue),
    };
    let res = crate::action_pipeline::apply_checked_action(&mut state, &mut undo, 0, &forged, epoch);
    assert!(res.is_err(), "forged Blue payment for Explosive Bolt must fail");
    assert_eq!(state.players[0].hand, before.players[0].hand);
    assert_eq!(state.players[0].pure_mana, before.players[0].pure_mana);
    assert_eq!(state.action_epoch, before.action_epoch);
    assert!(
        crate::card_payment::cost(
            &mk_data::cards::get_card(CARD_EXPLOSIVE_BOLT).unwrap(),
            EffectMode::Powered,
            Some(BasicManaColor::Blue),
        )
        .is_none()
    );
    assert!(
        crate::card_payment::cost(
            &mk_data::cards::get_card(CARD_EXPLOSIVE_BOLT).unwrap(),
            EffectMode::Powered,
            None,
        )
        .is_none()
    );
}

#[test]
fn universal_power_matches_both_colors_of_dual_color_cards() {
    use mk_data::cards::{
        CARD_EXPLOSIVE_BOLT, CARD_POWER_OF_CRYSTALS, CARD_RUSH_OF_ADRENALINE,
    };
    use mk_types::ids::ModifierId;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        SidewaysCondition,
    };

    let push_universal_power = |state: &mut GameState, color: BasicManaColor| {
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("up_base"),
            source: ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from("universal_power"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::SidewaysValue {
                new_value: 3,
                for_wounds: false,
                condition: None,
                mana_color: None,
                for_card_types: vec![],
                activation_group: None,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("up_match"),
            source: ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from("universal_power"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::SidewaysValue {
                new_value: 4,
                for_wounds: false,
                condition: Some(SidewaysCondition::WithManaMatchingColor),
                mana_color: Some(color),
                for_card_types: vec![],
                activation_group: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
    };

    let sideways_val = |mana: BasicManaColor, card_id: &str| -> u32 {
        let mut state = setup_game(vec![card_id]);
        push_universal_power(&mut state, mana);
        let def = mk_data::cards::get_card(card_id).unwrap();
        crate::card_play::get_effective_sideways_value_for_powered_by(
            &state,
            0,
            false,
            def.card_type,
            def.powered_by,
        )
    };

    // White matches Explosive Bolt (White/Red) and Chilling Stare (Blue/White), not others.
    assert_eq!(sideways_val(BasicManaColor::White, CARD_EXPLOSIVE_BOLT), 4);
    assert_eq!(sideways_val(BasicManaColor::White, CARD_CHILLING_STARE), 4);
    assert_eq!(sideways_val(BasicManaColor::White, CARD_RUSH_OF_ADRENALINE), 3);
    assert_eq!(sideways_val(BasicManaColor::White, CARD_POWER_OF_CRYSTALS), 3);

    // Red matches Explosive Bolt (White/Red) and Rush of Adrenaline (Red/Green), not others.
    assert_eq!(sideways_val(BasicManaColor::Red, CARD_EXPLOSIVE_BOLT), 4);
    assert_eq!(sideways_val(BasicManaColor::Red, CARD_RUSH_OF_ADRENALINE), 4);
    assert_eq!(sideways_val(BasicManaColor::Red, CARD_CHILLING_STARE), 3);
    assert_eq!(sideways_val(BasicManaColor::Red, CARD_POWER_OF_CRYSTALS), 3);

    // Actual sideways execution path uses full PoweredBy (not primary_color).
    let mut state = setup_game(vec![CARD_CHILLING_STARE]);
    push_universal_power(&mut state, BasicManaColor::White);
    let granted = crate::card_play::play_card_sideways_with_value(
        &mut state,
        0,
        0,
        SidewaysAs::Move,
    )
    .unwrap();
    assert_eq!(granted, 4, "Chilling Stare (Blue/White) must get 4 sideways with White Universal Power");
}

#[test]
fn dual_color_card_played_event_records_chosen_mana_color() {
    use mk_data::cards::CARD_POWER_OF_CRYSTALS;
    use mk_types::events::GameEvent;

    let mut state = setup_game(vec![CARD_POWER_OF_CRYSTALS]);
    let mut undo = UndoStack::new();
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let epoch = state.action_epoch;
    let res = crate::action_pipeline::apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .expect("powering Power of Crystals with Blue should succeed");

    let played_color = res.events.iter().find_map(|e| match e {
        GameEvent::CardPlayed {
            card_id,
            mana_color,
            ..
        } if card_id.as_str() == CARD_POWER_OF_CRYSTALS => *mana_color,
        _ => None,
    });
    assert_eq!(played_color, Some(BasicManaColor::Blue));
}

#[test]
fn power_of_crystals_basic_omitted_when_all_colors_owned() {
    use mk_data::cards::CARD_POWER_OF_CRYSTALS;

    let mut state = setup_game(vec![CARD_POWER_OF_CRYSTALS]);
    state.players[0].crystals.red = 1;
    state.players[0].crystals.blue = 1;
    state.players[0].crystals.green = 1;
    state.players[0].crystals.white = 1;
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
        }),
        "Power of Crystals basic must not be enumerated when all 4 crystal colors are owned"
    );
    assert!(
        legal.actions.contains(&LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
            sideways_as: SidewaysAs::Move,
        }),
        "Power of Crystals sideways play must remain enumerated when all 4 crystal colors are owned"
    );

    state.players[0].crystals.white = 0;
    let legal_unowned = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal_unowned.actions.contains(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
        }),
        "Power of Crystals basic must be enumerated when at least one crystal color is unowned"
    );
}

#[test]
fn noop_banners_suppress_play_card_basic_across_windows() {
    use mk_data::cards::{
        CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FEAR,
        CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_GLORY, CARD_BANNER_OF_PROTECTION,
    };
    use mk_data::units::UNIT_PEASANTS;
    use mk_types::ids::{UnitId, UnitInstanceId};

    const NOOP_BANNERS: &[&str] = &[
        CARD_BANNER_OF_COURAGE,
        CARD_BANNER_OF_FORTITUDE,
        CARD_BANNER_OF_PROTECTION,
        CARD_BANNER_OF_FEAR,
        CARD_BANNER_OF_GLORY,
    ];

    for &banner_id in NOOP_BANNERS {
        for window in [None, Some(PlayerFlags::IS_INTERACTING), Some(PlayerFlags::IS_RESTING)] {
            let mut state = setup_game(vec![banner_id]);
            state.players[0].units.push(PlayerUnit {
                instance_id: UnitInstanceId::from("unit_0"),
                unit_id: UnitId::from(UNIT_PEASANTS),
                level: 1,
                state: UnitState::Spent,
                wounded: true,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
            if let Some(flag) = window {
                state.players[0].flags.insert(flag);
            }
            let mut undo = UndoStack::new();
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

            assert!(
                !legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == banner_id
                )),
                "{banner_id} must not emit PlayCardBasic in window {window:?}"
            );
            let has_sideways = legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == banner_id
            ));
            let has_assign_banner = legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::AssignBanner { card_id, .. } if card_id.as_str() == banner_id
            ));
            if window == Some(PlayerFlags::IS_RESTING) {
                assert!(
                    !has_sideways,
                    "{banner_id} must not emit PlayCardSideways while resting"
                );
                assert!(
                    !has_assign_banner,
                    "{banner_id} must not emit AssignBanner while resting"
                );
            } else {
                assert!(
                    has_sideways,
                    "{banner_id} must still emit PlayCardSideways in window {window:?}"
                );
                assert!(
                    has_assign_banner,
                    "{banner_id} must still emit AssignBanner in window {window:?}"
                );
            }
            // Non-combat-only Noop banners remain playable powered outside combat.
            if matches!(
                banner_id,
                CARD_BANNER_OF_COURAGE
                    | CARD_BANNER_OF_FORTITUDE
                    | CARD_BANNER_OF_PROTECTION
                    | CARD_BANNER_OF_GLORY
            ) {
                assert!(
                    legal.actions.iter().any(|a| matches!(
                        a,
                        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == banner_id
                    )),
                    "{banner_id} must still emit PlayCardPowered in window {window:?}"
                );
            }

            // Direct execution must fail without mutating state or undo stack.
            let pre_snapshot = serde_json::to_string(&state).unwrap();
            let pre_undo_depth = undo.depth();
            let direct_err = crate::card_play::play_card_with_undo(
                &mut state,
                0,
                0,
                false,
                None,
                Some(&mut undo),
            );
            assert_eq!(
                direct_err.unwrap_err(),
                crate::card_play::CardPlayError::NoBasicEffect,
                "play_card_with_undo must reject basic play for {banner_id} in window {window:?}"
            );
            let epoch = state.action_epoch;
            let err = crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardBasic {
                    hand_index: 0,
                    card_id: CardId::from(banner_id),
                },
                epoch,
            );
            assert!(
                err.is_err(),
                "apply_legal_action(PlayCardBasic) must fail for {banner_id} in window {window:?}"
            );
            assert_eq!(
                serde_json::to_string(&state).unwrap(),
                pre_snapshot,
                "state must remain untouched on error for {banner_id}"
            );
            assert_eq!(undo.depth(), pre_undo_depth, "undo stack must remain untouched on error");
        }
    }

    // In combat, all 3 combat-oriented Noop banners remain playable powered and sideways, never basic.
    for banner_id in [
        CARD_BANNER_OF_PROTECTION,
        CARD_BANNER_OF_FEAR,
        CARD_BANNER_OF_GLORY,
    ] {
        let (mut state, mut undo) = setup_card_combat(banner_id, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == banner_id
            )),
            "{banner_id} must not emit PlayCardBasic in combat"
        );
        // Banner of Protection combat playability is tracked separately in #1765.
        if matches!(banner_id, CARD_BANNER_OF_FEAR | CARD_BANNER_OF_GLORY) {
            assert!(
                legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == banner_id
                )),
                "{banner_id} must still emit PlayCardPowered in combat"
            );
        }
        assert!(
            legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == banner_id
            )),
            "{banner_id} must still emit PlayCardSideways in combat"
        );
        let pre_snapshot = serde_json::to_string(&state).unwrap();
        let pre_undo_depth = undo.depth();
        let epoch = state.action_epoch;
        assert!(
            crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardBasic {
                    hand_index: 0,
                    card_id: CardId::from(banner_id),
                },
                epoch,
            )
            .is_err()
        );
        assert_eq!(serde_json::to_string(&state).unwrap(), pre_snapshot);
        assert_eq!(undo.depth(), pre_undo_depth);
    }

    // Positive control: Banner of Command has basic_effect GainInfluence(4), so PlayCardBasic stays legal & works.
    let mut state = setup_game(vec![CARD_BANNER_OF_COMMAND]);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let cmd_basic = legal.actions.iter().find(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_COMMAND
    )).cloned();
    assert!(cmd_basic.is_some(), "Banner of Command must still emit PlayCardBasic when interacting");
    let epoch = state.action_epoch;
    crate::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, &cmd_basic.unwrap(), epoch)
        .expect("Banner of Command PlayCardBasic must succeed");
    assert_eq!(state.players[0].influence_points, 4);
}

#[test]
fn banner_fortitude_powered_not_enumerated_with_only_spent_unwounded_unit() {
    let mut state = setup_game(vec![CARD_BANNER_OF_FORTITUDE]);
    let mut unit = crate::make_unit("u0", UNIT_PEASANTS, 1, false);
    unit.state = UnitState::Spent;
    state.players[0].units.push(unit);

    let legal = enumerate_legal_actions(&state, 0);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_FORTITUDE
        )),
        "Banner of Fortitude powered must not be enumerated when units are only spent and unwounded"
    );
}

#[test]
fn banner_fortitude_and_courage_mysterious_box_blocked_in_pve_and_pvp_combat() {
    use mk_types::ids::PlayerId;

    let make_pvp = |p0: PlayerId, phase: PvpCombatPhase, sub_phase: PvpSubPhase| {
        Box::new(PvpCombatState {
            aggressor_id: p0.clone(),
            aggressor_idx: 0,
            defender_id: PlayerId::from("player_1"),
            defender_idx: 1,
            combat_hex_coord: mk_types::hex::HexCoord::new(0, 0),
            aggressor_origin: None,
            is_at_fortified_site: false,
            phase,
            sub_phase,
            current_attacker_id: Some(p0),
            defender_attendance: Some(PvpDefenderAttendance::Full),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: None,
            swiftness_removed: false,
            current_attack_unit_ids: vec![],
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: vec![],
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        })
    };

    for banner_id in [CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_COURAGE] {
        // PvE: all 4 combat phases
        for phase in [
            CombatPhase::RangedSiege,
            CombatPhase::Block,
            CombatPhase::AssignDamage,
            CombatPhase::Attack,
        ] {
            // Direct hand play must never emit PlayCardPowered
            let (mut state, mut undo) = setup_card_combat(banner_id, &[ENEMY_PROWLERS]);
            state.combat.as_mut().unwrap().phase = phase;
            let mut unit = crate::make_unit("u0", UNIT_PEASANTS, 1, banner_id == CARD_BANNER_OF_FORTITUDE);
            unit.state = UnitState::Spent;
            state.players[0].units.push(unit);

            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                !legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == banner_id
                )),
                "{banner_id} powered must not be playable from hand in PvE {phase:?}"
            );

            // MysteriousBox mid-combat exploit regression
            let mut box_state = setup_game(vec![CARD_MYSTERIOUS_BOX]);
            box_state.combat = state.combat.clone();
            box_state.players[0].units = state.players[0].units.clone();
            box_state.decks.artifact_deck = vec![CardId::from(banner_id)];
            box_state.decks.artifact_deck_initialized = true;
            let mut queue = crate::effect_queue::EffectQueue::new();
            queue.push(CardEffect::MysteriousBox, None);
            let drain = queue.drain(&mut box_state, 0);
            let crate::effect_queue::DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
            } = drain
            else {
                panic!("Expected MysteriousBox NeedsChoice, got {drain:?}");
            };
            box_state.players[0].pending.active = Some(mk_types::pending::ActivePending::Choice(
                mk_types::pending::PendingChoice {
                    card_id: Some(CardId::from(CARD_MYSTERIOUS_BOX)),
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: continuation
                        .into_iter()
                        .map(|q| mk_types::pending::ContinuationEntry {
                            effect: q.effect,
                            source_card_id: q.source_card_id,
                        })
                        .collect(),
                    resolution,
                    movement_bonus_applied: false,
                },
            ));
            let box_legal = enumerate_legal_actions_with_undo(&box_state, 0, &undo);
            assert!(
                !box_legal
                    .actions
                    .contains(&LegalAction::ResolveChoice { choice_index: 1 }),
                "MysteriousBox({banner_id}) must not expose powered option 1 in PvE {phase:?}: {:?}",
                box_legal.actions
            );
            assert!(
                box_legal
                    .actions
                    .contains(&LegalAction::ResolveChoice { choice_index: 2 }),
                "MysteriousBox({banner_id}) must keep Skip option 2 in PvE {phase:?}: {:?}",
                box_legal.actions
            );
            let _ = &mut undo;
        }

        // PvP: all 4 effective combat phases via RangedSiege & Melee
        for (phase, sub_phase) in [
            (PvpCombatPhase::RangedSiege, PvpSubPhase::Attack),
            (PvpCombatPhase::RangedSiege, PvpSubPhase::Block),
            (PvpCombatPhase::RangedSiege, PvpSubPhase::AssignDamage),
            (PvpCombatPhase::Melee, PvpSubPhase::Attack),
            (PvpCombatPhase::Melee, PvpSubPhase::Block),
            (PvpCombatPhase::Melee, PvpSubPhase::AssignDamage),
        ] {
            let mut box_state = setup_game(vec![CARD_MYSTERIOUS_BOX]);
            let p0 = box_state.players[0].id.clone();
            box_state.pvp_combat = Some(make_pvp(p0, phase, sub_phase));
            let mut unit = crate::make_unit("u0", UNIT_PEASANTS, 1, banner_id == CARD_BANNER_OF_FORTITUDE);
            unit.state = UnitState::Spent;
            box_state.players[0].units.push(unit);
            box_state.decks.artifact_deck = vec![CardId::from(banner_id)];
            box_state.decks.artifact_deck_initialized = true;

            let mut queue = crate::effect_queue::EffectQueue::new();
            queue.push(CardEffect::MysteriousBox, None);
            let drain = queue.drain(&mut box_state, 0);
            let crate::effect_queue::DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
            } = drain
            else {
                panic!("Expected MysteriousBox NeedsChoice, got {drain:?}");
            };
            box_state.players[0].pending.active = Some(mk_types::pending::ActivePending::Choice(
                mk_types::pending::PendingChoice {
                    card_id: Some(CardId::from(CARD_MYSTERIOUS_BOX)),
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: continuation
                        .into_iter()
                        .map(|q| mk_types::pending::ContinuationEntry {
                            effect: q.effect,
                            source_card_id: q.source_card_id,
                        })
                        .collect(),
                    resolution,
                    movement_bonus_applied: false,
                },
            ));
            let undo = UndoStack::new();
            let box_legal = enumerate_legal_actions_with_undo(&box_state, 0, &undo);
            assert!(
                !box_legal
                    .actions
                    .contains(&LegalAction::ResolveChoice { choice_index: 1 }),
                "MysteriousBox({banner_id}) must not expose powered option 1 in PvP {phase:?}/{sub_phase:?}: {:?}",
                box_legal.actions
            );
            assert!(
                box_legal
                    .actions
                    .contains(&LegalAction::ResolveChoice { choice_index: 2 }),
                "MysteriousBox({banner_id}) must keep Skip option 2 in PvP {phase:?}/{sub_phase:?}: {:?}",
                box_legal.actions
            );
        }
    }
}

#[test]
fn ritual_attack_requires_another_matching_action_card() {
    use mk_data::cards::{CARD_FIREBALL, CARD_RITUAL_ATTACK, CARD_RUBY_RING};

    for (label, extra_cards, expected_playable) in [
        ("solo", vec![], false),
        ("with wound", vec![CARD_WOUND], false),
        ("with spell", vec![CARD_FIREBALL], false),
        ("with artifact", vec![CARD_RUBY_RING], false),
        ("with second ritual attack", vec![CARD_RITUAL_ATTACK], true),
        ("with action card", vec![CARD_RAGE], true),
    ] {
        let (mut state, _undo) = setup_card_combat(CARD_RITUAL_ATTACK, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        for card_id in extra_cards {
            state.players[0].hand.push(CardId::from(card_id));
        }
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        let legal = enumerate_legal_actions(&state, 0);
        let has_basic = legal.actions.iter().any(|action| {
            matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RITUAL_ATTACK)
        });
        let has_powered = legal.actions.iter().any(|action| {
            matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RITUAL_ATTACK)
        });
        assert_eq!(
            has_basic, expected_playable,
            "basic playability mismatch for case '{label}'"
        );
        assert_eq!(
            has_powered, expected_playable,
            "powered playability mismatch for case '{label}'"
        );
    }

    // Concentration + Ritual Attack must reject when no third matching Action card remains.
    let (mut state, mut undo) = setup_card_combat(CARD_CONCENTRATION, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].hand.push(CardId::from(CARD_RITUAL_ATTACK));
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let legal = enumerate_legal_actions(&state, 0);
    assert!(
        !legal.actions.iter().any(|action| {
            matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        }),
        "Concentration powered must not offer Ritual Attack when no other Action card remains"
    );

    // Adding a matching Action card enables Concentration + Ritual Attack specifically.
    let ritual_powered = mk_data::cards::get_card(CARD_RITUAL_ATTACK)
        .unwrap()
        .powered_effect;
    assert!(!crate::legal_actions::cards::discard_costs_payable_with_hand(
        &ritual_powered,
        &[]
    ));
    assert!(crate::legal_actions::cards::discard_costs_payable_with_hand(
        &ritual_powered,
        &[CardId::from(CARD_RAGE)]
    ));
    state.players[0].hand.push(CardId::from(CARD_RAGE));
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
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            mk_types::pending::ChoiceResolution::BoostTarget {
                eligible_hand_indices,
            } => {
                let target_ids: Vec<&str> = eligible_hand_indices
                    .iter()
                    .map(|&idx| state.players[0].hand[idx].as_str())
                    .collect();
                assert!(
                    target_ids.contains(&CARD_RITUAL_ATTACK),
                    "expected Ritual Attack among BoostTarget choices, got {target_ids:?}"
                );
            }
            other => panic!("Expected BoostTarget, got {other:?}"),
        },
        other => panic!("Expected pending Choice, got {other:?}"),
    }
}

#[test]
fn combat_neutral_utility_cards_are_enumerated_and_applicable() {
    use mk_data::units::{UNIT_HERBALIST, UNIT_PEASANTS};

    // Force of Nature Basic is legal and applicable in RangedSiege and Block.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let (mut state, mut undo) = setup_card_combat(CARD_FORCE_OF_NATURE, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = phase;
        state.players[0]
            .units
            .push(crate::make_unit("u_peasants", UNIT_PEASANTS, 1, false));
        state.players[0]
            .units
            .push(crate::make_unit("u_herbalist", UNIT_HERBALIST, 1, false));

        let play_basic = LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FORCE_OF_NATURE),
        };
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.contains(&play_basic),
            "Force of Nature Basic must be legal in {phase:?}"
        );
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &play_basic,
            epoch,
        )
        .expect("Force of Nature Basic should apply cleanly");
        assert!(matches!(
            &state.players[0].pending.active,
            Some(ActivePending::Choice(choice))
                if matches!(
                    &choice.resolution,
                    mk_types::pending::ChoiceResolution::SelectUnitModifier { eligible_unit_indices }
                        if eligible_unit_indices == &[0, 1]
                )
        ));
        let choose_unit = LegalAction::ResolveChoice { choice_index: 1 };
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &choose_unit,
            epoch,
        )
        .expect("selecting Force of Nature target unit should succeed");
        assert!(state.active_modifiers.iter().any(|m| {
            m.scope == mk_types::modifier::ModifierScope::OneUnit { unit_index: 1 }
                && m.duration == mk_types::modifier::ModifierDuration::Combat
                && matches!(
                    &m.effect,
                    mk_types::modifier::ModifierEffect::GrantResistances { resistances }
                        if resistances == &[ResistanceElement::Physical]
                )
        }));
    }

    // Rush of Adrenaline Basic and Powered are legal in RangedSiege, Block, and Attack.
    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
    ] {
        let (mut state, mut undo) = setup_card_combat(CARD_RUSH_OF_ADRENALINE, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = phase;
        state.source.dice.clear();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let play_basic = LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        };
        let play_powered = LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
            mana_color: Some(BasicManaColor::Red),
        };
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.contains(&play_basic),
            "Rush of Adrenaline Basic must be legal in {phase:?}"
        );
        assert!(
            legal.actions.contains(&play_powered),
            "Rush of Adrenaline Powered must be legal in {phase:?}"
        );
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &play_basic,
            epoch,
        )
        .expect("Rush of Adrenaline Basic should apply cleanly");
        assert!(state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::RushOfAdrenalineActive {
                    mode: mk_types::modifier::RushOfAdrenalineMode::Basic,
                    remaining_draws: 3,
                    thrown_first_wound: false,
                }
            )
        }));
    }

    // Energy Flow Basic is legal in RangedSiege, Block, and Attack with a spent unit.
    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
    ] {
        let (mut state, mut undo) = setup_card_combat(CARD_ENERGY_FLOW, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = phase;
        state.source.dice.clear();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let mut spent = crate::make_unit("u_peasants", UNIT_PEASANTS, 1, false);
        spent.state = UnitState::Spent;
        state.players[0].units.push(spent);

        let play_basic = LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ENERGY_FLOW),
        };
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.contains(&play_basic),
            "Energy Flow Basic must be legal in {phase:?} with a spent unit"
        );
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &play_basic,
            epoch,
        )
        .expect("Energy Flow Basic should apply cleanly");
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    }
}

#[test]
fn force_of_nature_basic_respects_outside_combat_attack_phase_and_no_units() {
    use mk_data::units::UNIT_PEASANTS;

    // Outside combat: CardCategory::Combat still blocks Force of Nature Basic.
    let mut normal_state = setup_game(vec![CARD_FORCE_OF_NATURE]);
    normal_state
        .players[0]
        .units
        .push(crate::make_unit("u_peasants", UNIT_PEASANTS, 1, false));
    let normal_legal = enumerate_legal_actions(&normal_state, 0);
    assert!(!normal_legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FORCE_OF_NATURE)
    }));

    // Attack phase with units: resistance gives no value after damage assignment.
    let (mut attack_state, _undo) = setup_card_combat(CARD_FORCE_OF_NATURE, &[ENEMY_PROWLERS]);
    attack_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    attack_state
        .players[0]
        .units
        .push(crate::make_unit("u_peasants", UNIT_PEASANTS, 1, false));
    let attack_legal = enumerate_legal_actions(&attack_state, 0);
    assert!(!attack_legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FORCE_OF_NATURE)
    }));

    // RangedSiege/Block with no units: unresolvable, so still absent.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let (mut no_unit_state, _undo) =
            setup_card_combat(CARD_FORCE_OF_NATURE, &[ENEMY_PROWLERS]);
        no_unit_state.combat.as_mut().unwrap().phase = phase;
        let legal = enumerate_legal_actions(&no_unit_state, 0);
        assert!(!legal.actions.iter().any(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FORCE_OF_NATURE)
        }));
    }
}

#[test]
fn rush_of_adrenaline_powered_applies_in_combat() {
    let (mut state, mut undo) = setup_card_combat(CARD_RUSH_OF_ADRENALINE, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let play_powered = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        mana_color: Some(BasicManaColor::Green),
    };
    let legal = enumerate_legal_actions(&state, 0);
    assert!(legal.actions.contains(&play_powered));
    let epoch = state.action_epoch;
    crate::action_pipeline::apply_checked_action(&mut state, &mut undo, 0, &play_powered, epoch)
        .expect("Rush of Adrenaline Powered should apply cleanly in Attack phase");
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::RushOfAdrenalineActive {
                mode: mk_types::modifier::RushOfAdrenalineMode::Powered,
                remaining_draws: 3,
                thrown_first_wound: false,
            }
        )
    }));
}

#[test]
fn energy_flow_basic_requires_maze_allowed_spent_unit_in_combat() {
    use mk_data::units::{UNIT_HERBALIST, UNIT_PEASANTS};

    let (mut state, _undo) = setup_card_combat(CARD_ENERGY_FLOW, &[ENEMY_PROWLERS]);
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let herbalist = crate::make_unit("herb", UNIT_HERBALIST, 1, false);
    let mut blocked_spent = crate::make_unit("blocked", UNIT_PEASANTS, 1, false);
    blocked_spent.state = UnitState::Spent;
    state.players[0].units.push(herbalist);
    state.players[0].units.push(blocked_spent);
    state.players[0].maze_entry = Some(mk_types::state::MazeEntryState {
        hex_coord: state.players[0].position.unwrap_or_else(|| mk_types::hex::HexCoord::new(0, 0)),
        site_type: SiteType::Maze,
        chosen_unit_instance_id: Some(UnitInstanceId::from("herb")),
        baseline_move_points: 0,
    });

    let legal = enumerate_legal_actions(&state, 0);
    assert!(
        !legal.actions.iter().any(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_ENERGY_FLOW)
        }),
        "Energy Flow Basic must not be offered when only a Maze-blocked unit is spent"
    );

    // Making the Maze-allowed unit spent unlocks Energy Flow Basic in combat.
    state.players[0].units[0].state = UnitState::Spent;
    let legal = enumerate_legal_actions(&state, 0);
    assert!(legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_ENERGY_FLOW)
    }));
}

#[test]
fn pending_ready_unit_and_combat_neutral_leaves_respect_phase_rules() {
    use crate::legal_actions::cards::{
        is_pending_option_dominated, CombatPlayabilityContext,
    };
    use mk_data::units::UNIT_PEASANTS;

    let (mut state, _undo) = setup_card_combat(CARD_MARCH, &[ENEMY_PROWLERS]);
    let mut spent = crate::make_unit("u_peasants", UNIT_PEASANTS, 1, false);
    spent.state = UnitState::Spent;
    state.players[0].units.push(spent);

    let ready_unit = CardEffect::ReadyUnit { max_level: 2 };
    let wound_immunity = CardEffect::GrantWoundImmunity;
    let select_unit_mod = CardEffect::SelectUnitForModifier {
        modifier: mk_types::modifier::ModifierEffect::GrantResistances {
            resistances: vec![ResistanceElement::Physical],
        },
        duration: mk_types::modifier::ModifierDuration::Combat,
    };
    let energy_flow_basic = CardEffect::EnergyFlow { heal: false };
    let block = CardEffect::GainBlock {
        amount: 2,
        element: Element::Physical,
    };

    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
    ] {
        let ctx = CombatPlayabilityContext::from_state(&state, 0, phase);
        assert!(
            !is_pending_option_dominated(&ready_unit, false, false, Some(&ctx)),
            "ReadyUnit must remain allowed in {phase:?}"
        );
        assert!(
            !is_pending_option_dominated(&wound_immunity, false, false, Some(&ctx)),
            "GrantWoundImmunity must remain allowed in {phase:?}"
        );
        assert!(
            !is_pending_option_dominated(&energy_flow_basic, false, false, Some(&ctx)),
            "EnergyFlow basic must remain allowed in {phase:?}"
        );
        assert_eq!(
            is_pending_option_dominated(&select_unit_mod, false, false, Some(&ctx)),
            phase == CombatPhase::Attack,
            "SelectUnitForModifier must be kept in RangedSiege/Block and dropped in Attack"
        );
    }

    // With another non-dominated option (GainBlock), the deadlock fallback cannot mask ReadyUnit pruning.
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.players[0].pending.active = Some(ActivePending::Choice(mk_types::pending::PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![block, ready_unit],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: mk_types::pending::ChoiceResolution::Standard,
    }));
    let legal = enumerate_legal_actions(&state, 0);
    assert!(legal.actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    assert!(
        legal.actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }),
        "ReadyUnit pending choice option must not be dropped in Block phase"
    );
}

#[test]
fn healing_and_non_combat_effects_remain_blocked_in_all_combat_phases() {
    use crate::legal_actions::cards::{
        contains_combat_forbidden_effect, is_combat_effect_dominated, is_pending_option_dominated,
        CombatPlayabilityContext,
    };
    use mk_data::units::UNIT_PEASANTS;

    let block = CardEffect::GainBlock {
        amount: 2,
        element: Element::Physical,
    };
    let forbidden_effects = [
        CardEffect::EnergyFlow { heal: true },
        CardEffect::Cure { amount: 2 },
        CardEffect::HealUnit { max_level: 3 },
        CardEffect::HealAllUnits,
        CardEffect::ReadyAllUnits,
    ];
    let neutral_non_combat = [
        CardEffect::ReadyUnitsBudget { total_levels: 3 },
        CardEffect::RollDieForWound { die_count: 1 },
    ];

    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
    ] {
        // Energy Steal (EnergyFlow powered) remains blocked even with mana and a spent wounded unit.
        let (mut ef_state, _undo) = setup_card_combat(CARD_ENERGY_FLOW, &[ENEMY_PROWLERS]);
        ef_state.combat.as_mut().unwrap().phase = phase;
        give_strong_spell_mana(&mut ef_state, ManaColor::Green);
        let mut wounded_spent = crate::make_unit("u_peasants", UNIT_PEASANTS, 1, true);
        wounded_spent.state = UnitState::Spent;
        ef_state.players[0].units.push(wounded_spent);
        let ef_legal = enumerate_legal_actions(&ef_state, 0);
        assert!(
            !ef_legal.actions.iter().any(|a| {
                matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_ENERGY_FLOW)
            }),
            "Energy Steal (EnergyFlow powered) must remain blocked in {phase:?}"
        );

        // Cure Basic remains blocked even with Green mana, a wound in hand, and a wounded unit.
        let (mut cure_state, _undo) = setup_card_combat(CARD_CURE, &[ENEMY_PROWLERS]);
        cure_state.combat.as_mut().unwrap().phase = phase;
        cure_state.source.dice.clear();
        cure_state.players[0].hand.push(CardId::from(CARD_WOUND));
        cure_state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        cure_state
            .players[0]
            .units
            .push(crate::make_unit("u_peasants", UNIT_PEASANTS, 1, true));
        let cure_legal = enumerate_legal_actions(&cure_state, 0);
        assert!(
            !cure_legal.actions.iter().any(|a| {
                matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CURE)
            }),
            "Cure Basic must remain blocked in {phase:?}"
        );

        let ctx = CombatPlayabilityContext::from_state(&ef_state, 0, phase);
        for effect in &forbidden_effects {
            assert!(
                contains_combat_forbidden_effect(effect),
                "{effect:?} must be classified as combat-forbidden"
            );
            assert!(
                is_combat_effect_dominated(&ef_state, 0, phase, effect),
                "{effect:?} must be dominated in {phase:?}"
            );
            assert!(
                is_pending_option_dominated(effect, false, false, Some(&ctx)),
                "{effect:?} pending option must be dominated in {phase:?}"
            );
            let compound = CardEffect::Compound {
                effects: vec![block.clone(), effect.clone()],
            };
            assert!(
                is_combat_effect_dominated(&ef_state, 0, phase, &compound),
                "Compound with {effect:?} must remain forbidden in {phase:?}"
            );
        }
        for effect in &neutral_non_combat {
            assert!(
                is_combat_effect_dominated(&ef_state, 0, phase, effect),
                "{effect:?} must remain blocked standalone in {phase:?}"
            );
        }
    }
}
