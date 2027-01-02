//! Integration and edge-case tests for all 12 Shades of Tezla Faction Token abilities (`#527`).

use super::*;
use crate::combat_resolution::{evaluate_hero_damage, EffectiveEnemyAttack};
use crate::legal_actions::enumerate_legal_actions;
use mk_data::cards::{
    CARD_AGILITY, CARD_CONCENTRATION, CARD_DETERMINATION, CARD_FIREBALL, CARD_GOLDYX_WILL_FOCUS,
    CARD_IMPROVISATION, CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_RAGE, CARD_SWIFT_BOLT, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_ORC_STONETHROWERS, ENEMY_PROWLERS};
use mk_data::faction_tokens::{
    ALL_FACTION_TOKENS, AMULET_OF_REAWAKENING, CLOAK_OF_SHIELDING, FIRE_GEM, GHOSTLY_ELIXIR,
    HEALING_HERBS, ICE_SHARD, MYSTICAL_MAP, ORB_OF_TWILIGHT, STAFF_OF_CONCEALMENT,
    TOME_OF_RELEARNING, VAMPIRIC_CHALICE, VIAL_OF_TOXIN,
};
use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
use mk_data::skills::{
    SKILL_BRAEVALAR_FERAL_ALLIES, SKILL_BRAEVALAR_SECRET_WAYS, SKILL_KRANG_MASTER_OF_CHAOS,
    SKILL_NOROWAS_BONDS_OF_LOYALTY, SKILL_NOROWAS_PRAYER_OF_WEATHER,
};
use mk_data::units::UNIT_PEASANTS;
use mk_types::hex::HexCoord;
use mk_types::ids::{FactionTokenId, SourceDieId, UnitInstanceId};
use mk_types::modifier::{ModifierEffect, ModifierSource, RuleOverride};
use mk_types::pending::{ChoiceResolution, PendingChoice};
use mk_types::scoring::ExpansionId;

fn shades_of_tezla_config() -> ScenarioConfig {
    let mut config = mk_data::scenarios::first_reconnaissance();
    config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    config
}

fn setup_sot_game(seed: u32, hand: Vec<&str>) -> GameState {
    let mut state = crate::setup::create_solo_game_with_scenario(
        seed,
        Hero::Arythea,
        shades_of_tezla_config(),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = hand.into_iter().map(CardId::from).collect();
    state
}

fn give_usable_token(state: &mut GameState, token_id: &str) {
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(token_id),
        acquired_this_turn: false,
    });
}

fn enter_combat(state: &mut GameState, enemy_ids: &[&str], phase: CombatPhase) {
    let tokens: Vec<EnemyTokenId> = enemy_ids
        .iter()
        .map(|id| EnemyTokenId::from(format!("{id}_1")))
        .collect();
    crate::combat::execute_enter_combat(state, 0, &tokens, false, None, Default::default())
        .unwrap();
    state.combat.as_mut().unwrap().phase = phase;
}

fn use_token(state: &mut GameState, undo: &mut UndoStack, token_id: &str) -> ApplyResult {
    let tid = FactionTokenId::from(token_id);
    apply_enumerated(state, undo, |a| {
        matches!(a, LegalAction::UseFactionToken { token_id } if token_id == &tid)
    })
}

fn assert_free_action_flags_untouched(state: &GameState) {
    let flags = state.players[0].flags;
    assert!(!flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(!flags.contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
}

fn give_mana_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn resolve_choice_matching(
    state: &mut GameState,
    undo: &mut UndoStack,
    predicate: impl Fn(&CardEffect) -> bool,
) {
    if let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active {
        let idx = choice
            .options
            .iter()
            .position(predicate)
            .expect("expected matching option in pending choice");
        resolve_choice(state, undo, idx);
    }
}

// =============================================================================
// 1. Enumerate -> Apply Matrix across all 12 tokens & phases (incl. KNOCKED_OUT)
// =============================================================================

#[test]
fn enumerate_apply_contract_all_12_tokens_across_phases_and_knocked_out() {
    let contexts: &[(&str, bool, Option<CombatPhase>, bool, bool, bool)] = &[
        ("normal", false, None, false, false, false),
        ("ranged_siege", true, Some(CombatPhase::RangedSiege), false, false, false),
        ("block", true, Some(CombatPhase::Block), false, false, false),
        ("assign_damage", true, Some(CombatPhase::AssignDamage), false, false, false),
        ("attack", true, Some(CombatPhase::Attack), false, false, false),
        ("resting", false, None, true, false, false),
        ("interacting", false, None, false, true, false),
        ("knocked_out", true, Some(CombatPhase::AssignDamage), false, false, true),
    ];

    for def in ALL_FACTION_TOKENS {
        for &(ctx_name, in_combat, combat_phase, is_resting, is_interacting, knocked_out) in contexts
        {
            let mut state = setup_sot_game(42, vec![CARD_WOUND, CARD_RAGE]);
            let mut undo = UndoStack::new();
            give_usable_token(&mut state, def.id);
            state.players[0].discard.push(CardId::from(CARD_WOUND));
            state.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_FERAL_ALLIES)];
            state.offers.common_skills = vec![SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER)];
            state.source.dice = vec![SourceDie {
                id: SourceDieId::from("die_black"),
                color: ManaColor::Black,
                is_depleted: false,
                taken_by_player_id: None,
            }];

            if is_resting {
                state.players[0].flags.insert(PlayerFlags::IS_RESTING);
            }
            if is_interacting {
                state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
            }
            if knocked_out {
                state.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);
            }
            if in_combat {
                enter_combat(&mut state, &[ENEMY_DIGGERS], combat_phase.unwrap());
            }

            let tid = FactionTokenId::from(def.id);
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let maybe_action = legal
                .actions
                .iter()
                .find(|a| matches!(a, LegalAction::UseFactionToken { token_id } if token_id == &tid))
                .cloned();

            if let Some(action) = maybe_action {
                let res = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch);
                assert!(
                    res.is_ok(),
                    "token={} ctx={ctx_name} enumerated UseFactionToken must succeed",
                    def.id
                );
                assert_free_action_flags_untouched(&state);
                // Resolve any follow-up choice produced by the token.
                while let Some(ActivePending::Choice(_)) = state.players[0].pending.active {
                    let follow = enumerate_legal_actions_with_undo(&state, 0, &undo);
                    let first_choice = follow
                        .actions
                        .iter()
                        .find(|a| matches!(a, LegalAction::ResolveChoice { .. }))
                        .cloned()
                        .expect("pending choice must enumerate at least one ResolveChoice");
                    assert!(
                        apply_legal_action(&mut state, &mut undo, 0, &first_choice, follow.epoch)
                            .is_ok(),
                        "token={} ctx={ctx_name} follow-up ResolveChoice must succeed",
                        def.id
                    );
                }
            }
        }
    }
}

#[test]
fn acquired_this_turn_and_same_name_limit_apply_to_use_faction_token() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let amulet = FactionTokenId::from(AMULET_OF_REAWAKENING);

    // Newly acquired copy is locked.
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: amulet.clone(),
        acquired_this_turn: true,
    });
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::UseFactionToken { token_id } if token_id == &amulet)));

    // Add two older usable copies; only one may be used this turn.
    give_usable_token(&mut state, AMULET_OF_REAWAKENING);
    give_usable_token(&mut state, AMULET_OF_REAWAKENING);
    let count = enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::UseFactionToken { token_id } if token_id == &amulet))
        .count();
    assert_eq!(count, 1, "must deduplicate duplicate owned tokens");

    use_token(&mut state, &mut undo, AMULET_OF_REAWAKENING);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 1);
    assert!(!enumerate_legal_actions(&state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::UseFactionToken { token_id } if token_id == &amulet)));
}

// =============================================================================
// 2. Fire Gem + Ice Shard + Ghostly Elixir + Vial of Toxin
// =============================================================================

#[test]
fn fire_gem_and_ice_shard_combine_to_cold_fire_and_drop_vial_of_toxin() {
    let mut state = setup_sot_game(42, vec![CARD_RAGE]);
    let mut undo = UndoStack::new();
    enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
    give_usable_token(&mut state, FIRE_GEM);
    give_usable_token(&mut state, ICE_SHARD);
    give_usable_token(&mut state, VIAL_OF_TOXIN);

    use_token(&mut state, &mut undo, FIRE_GEM);
    use_token(&mut state, &mut undo, ICE_SHARD);
    use_token(&mut state, &mut undo, VIAL_OF_TOXIN);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
    });
    resolve_choice_matching(&mut state, &mut undo, |e| {
        matches!(e, CardEffect::GainAttack { .. })
    });

    let acc = &state.players[0].combat_accumulator.attack;
    // Rage basic = 2 physical melee. Fire + Ice -> ColdFire; Vial of Toxin bonus is LOST and consumed.
    assert_eq!(acc.normal, 2);
    assert_eq!(acc.normal_elements.cold_fire, 2);
    assert_eq!(acc.normal_elements.physical, 0);
    assert_eq!(acc.normal_elements.fire, 0);
    assert_eq!(acc.normal_elements.ice, 0);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::SingleCardElement { .. } | ModifierEffect::PhysicalAttackSourceBonus { .. }
    )));
}

#[test]
fn fire_ice_ghostly_reject_sideways_spells_concentration_maximal_effect_and_agility() {
    // 1. Sideways attack: Fire Gem / Ice Shard / Ghostly Elixir stay unconsumed; Vial of Toxin grants +3.
    {
        let mut state = setup_sot_game(42, vec![CARD_MARCH]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_usable_token(&mut state, FIRE_GEM);
        give_usable_token(&mut state, VIAL_OF_TOXIN);
        use_token(&mut state, &mut undo, FIRE_GEM);
        use_token(&mut state, &mut undo, VIAL_OF_TOXIN);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Attack, .. })
        });
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.normal, 4, "sideways 1 + Vial of Toxin +3 = 4");
        assert_eq!(acc.normal_elements.physical, 4);
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })));
    }

    // 2. Spell (Fireball basic = 5 Fire Ranged): Ice Shard stays unconsumed (does NOT become ColdFire).
    {
        let mut state = setup_sot_game(42, vec![CARD_FIREBALL]);
        let mut undo = UndoStack::new();
        state.source.dice.clear();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::RangedSiege);
        give_mana_token(&mut state, ManaColor::Red);
        give_usable_token(&mut state, ICE_SHARD);
        use_token(&mut state, &mut undo, ICE_SHARD);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FIREBALL)
        });
        while let Some(ActivePending::Choice(_)) = state.players[0].pending.active {
            resolve_choice(&mut state, &mut undo, 0);
        }
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.ranged_elements.fire, 5);
        assert_eq!(acc.ranged_elements.cold_fire, 0);
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })));
    }

    // 3. Concentration powered boosting Rage: Fire Gem stays unconsumed.
    {
        let mut state = setup_sot_game(42, vec![CARD_CONCENTRATION, CARD_RAGE]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_mana_token(&mut state, ManaColor::Green);
        give_usable_token(&mut state, FIRE_GEM);
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.normal_elements.fire, 0, "Concentration combo must reject Fire Gem");
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })));
    }

    // 3b. Goldyx Will Focus powered boosting Rage: Fire Gem stays unconsumed and Ghostly Elixir
    // does not make Will Focus playable in RangedSiege with only melee Rage.
    {
        let mut state = setup_sot_game(42, vec![CARD_GOLDYX_WILL_FOCUS, CARD_RAGE]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_mana_token(&mut state, ManaColor::Green);
        give_usable_token(&mut state, FIRE_GEM);
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS)
        });
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.normal, 7, "Will Focus powered + Rage should deal 4 + 3 = 7 attack");
        assert_eq!(
            acc.normal_elements.fire, 0,
            "Will Focus combo must reject Fire Gem"
        );
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })));
    }
    {
        let mut state = setup_sot_game(42, vec![CARD_GOLDYX_WILL_FOCUS, CARD_RAGE]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::RangedSiege);
        give_mana_token(&mut state, ManaColor::Green);
        give_usable_token(&mut state, GHOSTLY_ELIXIR);
        use_token(&mut state, &mut undo, GHOSTLY_ELIXIR);
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            !legal.actions.iter().any(|a| {
                matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS)
            }),
            "Ghostly Elixir must NOT enable Will Focus combo in RangedSiege with only melee Rage"
        );
    }

    // 4. Maximal Effect combo with Rage: Fire Gem stays unconsumed.
    {
        let mut state = setup_sot_game(42, vec![CARD_MAXIMAL_EFFECT, CARD_RAGE]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_usable_token(&mut state, FIRE_GEM);
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        if matches!(
            state.players[0].pending.active,
            Some(ActivePending::MaximalEffect(_))
        ) {
            apply_enumerated(&mut state, &mut undo, |a| {
                matches!(a, LegalAction::ResolveMaximalEffect { .. })
            });
        }
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.normal_elements.fire, 0, "Maximal Effect combo must reject Fire Gem");
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })));
    }

    // 5. Agility Move->Attack conversion: Ghostly Elixir stays unconsumed.
    {
        let mut state = setup_sot_game(42, vec![CARD_AGILITY]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_usable_token(&mut state, GHOSTLY_ELIXIR);
        use_token(&mut state, &mut undo, GHOSTLY_ELIXIR);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_AGILITY)
        });
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ConvertMoveToAttack { .. })
        });
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardRanged)));
    }
}

#[test]
fn card_boost_combo_flag_rejects_choice_boost_and_resets_for_subsequent_standalone_rage() {
    use mk_data::cards::CARD_IMPROVISATION;

    // 1. Concentration powered boosting choice-based Improvisation (picking Attack):
    //    Fire Gem must still reject the combo even though source_card_id is Improvisation,
    //    and CARD_BOOST_COMBO_ACTIVE must be cleared once the choice finishes.
    {
        let mut state =
            setup_sot_game(42, vec![CARD_CONCENTRATION, CARD_IMPROVISATION, CARD_MARCH]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_mana_token(&mut state, ManaColor::Green);
        give_usable_token(&mut state, FIRE_GEM);
        use_token(&mut state, &mut undo, FIRE_GEM);

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        // Pick Improvisation (index 0); March is auto-discarded as the only remaining non-wound.
        resolve_choice(&mut state, &mut undo, 0);
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::CARD_BOOST_COMBO_ACTIVE));

        let attack_choice_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => choice
                .options
                .iter()
                .position(|opt| matches!(opt, mk_types::effect::CardEffect::GainAttack { .. }))
                .expect("Improvisation must offer GainAttack in Attack phase"),
            other => panic!("expected Improvisation Choice pending, got {other:?}"),
        };
        resolve_choice(&mut state, &mut undo, attack_choice_idx);

        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.normal, 7, "boosted Improvisation Attack should be 5 + 2 = 7");
        assert_eq!(
            acc.normal_elements.fire, 0,
            "Concentration + Improvisation combo must reject Fire Gem"
        );
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })));
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::CARD_BOOST_COMBO_ACTIVE));
    }

    // 2. Standalone Rage played later in the same turn AFTER Concentration + March
    //    MUST be accepted by Fire Gem.
    {
        let mut state = setup_sot_game(42, vec![CARD_CONCENTRATION, CARD_MARCH, CARD_RAGE]);
        let mut undo = UndoStack::new();
        give_mana_token(&mut state, ManaColor::Green);
        give_usable_token(&mut state, FIRE_GEM);

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        if matches!(state.players[0].pending.active, Some(ActivePending::Choice(_))) {
            resolve_choice(&mut state, &mut undo, 0);
        }
        assert_eq!(state.players[0].move_points, 6, "Concentration should boost March to Move 6");
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::CARD_BOOST_COMBO_ACTIVE));

        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
        });
        resolve_choice_matching(&mut state, &mut undo, |opt| {
            matches!(opt, mk_types::effect::CardEffect::GainAttack { .. })
        });
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(
            acc.normal_elements.fire, 2,
            "standalone Rage after Concentration + March must accept Fire Gem"
        );
        assert!(!state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })));
    }

    // 3. Standalone Rage played later in the same turn AFTER Concentration Basic
    //    MUST be accepted by Fire Gem.
    {
        let mut state = setup_sot_game(42, vec![CARD_CONCENTRATION, CARD_RAGE]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_usable_token(&mut state, FIRE_GEM);

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        if matches!(state.players[0].pending.active, Some(ActivePending::Choice(_))) {
            resolve_choice(&mut state, &mut undo, 0);
        }
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
        });
        resolve_choice_matching(&mut state, &mut undo, |opt| {
            matches!(opt, mk_types::effect::CardEffect::GainAttack { .. })
        });
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(
            acc.normal_elements.fire, 2,
            "standalone Rage after Concentration Basic must accept Fire Gem"
        );
    }

    // 4. Rejected powered-card play (ManaSourceRequired) must NOT clear CARD_BOOST_COMBO_ACTIVE.
    {
        let mut state = setup_sot_game(42, vec![CARD_MARCH]);
        state.source.dice.clear();
        state.players[0].crystals = Default::default();
        state.players[0].pure_mana.clear();
        state.players[0]
            .flags
            .insert(PlayerFlags::CARD_BOOST_COMBO_ACTIVE);
        let err = crate::card_play::play_card(&mut state, 0, 0, true, None).unwrap_err();
        assert_eq!(err, crate::card_play::CardPlayError::ManaSourceRequired);
        assert!(
            state.players[0]
                .flags
                .contains(PlayerFlags::CARD_BOOST_COMBO_ACTIVE),
            "rejected play_card must preserve CARD_BOOST_COMBO_ACTIVE"
        );
    }
}

#[test]
fn ghostly_elixir_enables_melee_action_in_ranged_siege_and_stacks_with_vial_ranged_bonus() {
    let mut state = setup_sot_game(42, vec![CARD_RAGE, CARD_MARCH, CARD_CONCENTRATION]);
    let mut undo = UndoStack::new();
    enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::RangedSiege);
    give_usable_token(&mut state, GHOSTLY_ELIXIR);
    give_usable_token(&mut state, VIAL_OF_TOXIN);

    // Before Ghostly Elixir: Rage basic is NOT legal in RangedSiege.
    assert!(!enumerate_legal_actions(&state, 0).actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
    }));

    use_token(&mut state, &mut undo, GHOSTLY_ELIXIR);
    use_token(&mut state, &mut undo, VIAL_OF_TOXIN);

    // After Ghostly Elixir: Rage IS legal in RangedSiege; sideways attack and Concentration are NOT.
    let legal = enumerate_legal_actions(&state, 0);
    assert!(legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
    }));
    assert!(!legal.actions.iter().any(|a| {
        matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Attack, .. })
    }));

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
    });
    resolve_choice_matching(&mut state, &mut undo, |e| {
        matches!(e, CardEffect::GainAttack { .. })
    });
    let acc = &state.players[0].combat_accumulator.attack;
    // Rage (2) becomes Ranged -> Vial of Toxin adds +2 (ranged bonus) = 4 Ranged Physical.
    assert_eq!(acc.ranged, 4);
    assert_eq!(acc.ranged_elements.physical, 4);
    assert_eq!(acc.normal, 0);
}

#[test]
fn fire_gem_works_on_block_improvisation_and_ranged_action_card() {
    // Block from Determination basic (2 physical block -> 2 Fire block)
    {
        let mut state = setup_sot_game(42, vec![CARD_DETERMINATION]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Block);
        give_usable_token(&mut state, FIRE_GEM);
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
        });
        resolve_choice_matching(&mut state, &mut undo, |e| {
            matches!(e, CardEffect::GainBlock { .. })
        });
        assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 2);
        assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 0);
    }

    // Improvisation attack choice (3 physical -> 3 Fire)
    {
        let mut state = setup_sot_game(42, vec![CARD_IMPROVISATION, CARD_MARCH]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
        give_usable_token(&mut state, FIRE_GEM);
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_IMPROVISATION)
        });
        // Pick Attack option inside Improvisation choice if prompted.
        if let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active {
            let atk_idx = choice
                .options
                .iter()
                .position(|opt| matches!(opt, CardEffect::GainAttack { .. }))
                .unwrap_or(0);
            resolve_choice(&mut state, &mut undo, atk_idx);
        }
        assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 3);
    }

    // Ranged Action card (Swift Bolt powered = 4 Physical Ranged -> 4 Fire Ranged)
    {
        let mut state = setup_sot_game(42, vec![CARD_SWIFT_BOLT]);
        let mut undo = UndoStack::new();
        enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::RangedSiege);
        give_mana_token(&mut state, ManaColor::White);
        give_usable_token(&mut state, FIRE_GEM);
        use_token(&mut state, &mut undo, FIRE_GEM);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFT_BOLT)
        });
        assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.fire, 4);
    }
}

#[test]
fn vial_of_toxin_works_on_unit_attack() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
    state.players[0].units.push(make_unit("u0", UNIT_PEASANTS, 1, false));
    give_usable_token(&mut state, VIAL_OF_TOXIN);
    use_token(&mut state, &mut undo, VIAL_OF_TOXIN);

    // Activate Peasants Attack 2 -> +3 melee bonus = 5 physical melee.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 0 } if unit_instance_id.as_str() == "u0")
    });
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 5);
}

// =============================================================================
// 3. Cloak of Shielding (Dedicated 1-wound negation, bypasses ArcaneImmunity)
// =============================================================================

#[test]
fn cloak_of_shielding_reduces_by_one_wound_preserving_riders_or_preventing_all() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    state.players[0].armor = 2;
    state.players[0].hand_limit = 2;
    give_usable_token(&mut state, CLOAK_OF_SHIELDING);
    let mut undo = UndoStack::new();
    enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::AssignDamage);
    use_token(&mut state, &mut undo, CLOAK_OF_SHIELDING);

    // Case A: 6 dmg vs 2 Armor, Poison + Paralyze + ArcaneImmunity -> 3 raw wounds -> 2 hand + 2 discard.
    let heavy_attack = EffectiveEnemyAttack::for_test(6, Element::Physical, true, true, true);
    let heavy_res = evaluate_hero_damage(&heavy_attack, &state.players[0], 0, &state.active_modifiers);
    assert_eq!(heavy_res.hand_wounds, 2);
    assert_eq!(heavy_res.discard_wounds, 2);
    assert_eq!(heavy_res.total_wounds, 4);
    assert_eq!(heavy_attack.vampiric_growth(heavy_res.hand_wounds), 2);
    assert!(heavy_res.consumed_ignore_next_wound_id.is_some());
    assert!(!heavy_res.wound_immunity_consumed);

    // Case B: 2 dmg vs 2 Armor, Poison + Paralyze + ArcaneImmunity -> 1 raw wound -> 0 wounds, no KO.
    let light_attack = EffectiveEnemyAttack::for_test(2, Element::Physical, true, true, true);
    let light_res = evaluate_hero_damage(&light_attack, &state.players[0], 1, &state.active_modifiers);
    assert_eq!(light_res.hand_wounds, 0);
    assert_eq!(light_res.discard_wounds, 0);
    assert_eq!(light_res.total_wounds, 0);
    assert!(!light_res.knocked_out);
    assert_eq!(light_attack.vampiric_growth(light_res.hand_wounds), 0);
    assert!(light_res.consumed_ignore_next_wound_id.is_some());
    assert!(!light_res.wound_immunity_consumed);

    // Veil of Mist ignores wound #1 and Cloak ignores wound #2 on a 3-wound attack.
    state.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    let mist_res = evaluate_hero_damage(&heavy_attack, &state.players[0], 0, &state.active_modifiers);
    assert_eq!(mist_res.hand_wounds, 1);
    assert_eq!(mist_res.discard_wounds, 1);
    assert_eq!(mist_res.total_wounds, 2);
    assert!(!mist_res.knocked_out);
    assert_eq!(heavy_attack.vampiric_growth(mist_res.hand_wounds), 1);
    assert!(mist_res.wound_immunity_consumed);
    assert!(mist_res.consumed_ignore_next_wound_id.is_some());

    // On a 1-wound attack, Veil zeroes the wound alone and preserves Cloak.
    let mist_light_res =
        evaluate_hero_damage(&light_attack, &state.players[0], 1, &state.active_modifiers);
    assert_eq!(mist_light_res.hand_wounds, 0);
    assert_eq!(mist_light_res.discard_wounds, 0);
    assert_eq!(mist_light_res.total_wounds, 0);
    assert!(!mist_light_res.knocked_out);
    assert_eq!(light_attack.vampiric_growth(mist_light_res.hand_wounds), 0);
    assert!(mist_light_res.wound_immunity_consumed);
    assert!(mist_light_res.consumed_ignore_next_wound_id.is_none());
}

// =============================================================================
// 4. Tome of Relearning
// =============================================================================

#[test]
fn tome_of_relearning_removes_old_passives_guards_center_and_bonds_and_refreshes_new_skill() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let feral = SkillId::from(SKILL_BRAEVALAR_FERAL_ALLIES);
    let secret_ways = SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS);
    let bonds = SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY);
    let prayer = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);

    state.players[0].skills = vec![feral.clone(), bonds.clone(), prayer.clone()];
    push_passive_skill_modifiers(&mut state, 0, &feral);
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(UnitInstanceId::from("bound_u0"));
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: prayer.clone(),
        owner_id: state.players[0].id.clone(),
        placement_turn: 1,
        payload: InteractiveSkillPayload::PrayerOfWeather,
    });
    state.offers.common_skills = vec![secret_ways.clone()];
    // Verify Feral Allies passive is currently active.
    assert_eq!(
        crate::movement::get_effective_explore_cost(&state.active_modifiers, &state.players[0].id),
        1
    );

    state.players[0].skill_cooldowns.used_this_turn.push(feral.clone());
    state.players[0].skill_cooldowns.used_this_round.push(secret_ways.clone());
    give_usable_token(&mut state, TOME_OF_RELEARNING);
    use_token(&mut state, &mut undo, TOME_OF_RELEARNING);

    // Only Feral Allies is eligible -> auto-swaps with sole offer Secret Ways.
    assert!(!state.players[0].skills.contains(&feral));
    assert!(state.players[0].skills.contains(&secret_ways));
    assert!(state.players[0].skills.contains(&bonds));
    assert!(state.players[0].skills.contains(&prayer));
    assert!(state.offers.common_skills.contains(&feral));
    assert!(!state.players[0].skill_cooldowns.used_this_turn.contains(&feral));
    assert!(!state.players[0].skill_cooldowns.used_this_round.contains(&secret_ways));

    // Old passive modifier removed (explore cost back to 2).
    assert_eq!(
        crate::movement::get_effective_explore_cost(&state.active_modifiers, &state.players[0].id),
        2
    );
    // New skill's passive modifier pushed (Secret Ways grants mountain cost 5 / TerrainSafe).
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            &m.source,
            ModifierSource::Skill { skill_id, .. } if skill_id == &secret_ways
        )
    }));
}

#[test]
fn tome_of_relearning_swap_into_master_of_chaos_remains_usable_same_turn() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let feral = SkillId::from(SKILL_BRAEVALAR_FERAL_ALLIES);
    let moc_skill = SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS);

    state.players[0].skills = vec![feral.clone()];
    crate::skills::activation::push_passive_skill_modifiers(&mut state, 0, &feral);
    state.offers.common_skills = vec![moc_skill.clone()];

    give_usable_token(&mut state, TOME_OF_RELEARNING);
    use_token(&mut state, &mut undo, TOME_OF_RELEARNING);

    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(state.players[0].skills.contains(&moc_skill));
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .contains(&moc_skill),
        "Mid-turn Tome of Relearning swap must not mark Master of Chaos in used_this_turn"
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
            LegalAction::UseSkill { skill_id } if skill_id == &moc_skill
        )),
        "Master of Chaos swapped in via Tome of Relearning must remain usable this turn"
    );

    activate_skill(&mut state, &mut undo, SKILL_KRANG_MASTER_OF_CHAOS);
    assert_eq!(
        state.players[0].master_of_chaos_state.as_ref().unwrap().position,
        crate::skills::skills_interactive::rotate_clockwise(initial_pos)
    );
}

// =============================================================================
// 5. Amulet of Reawakening & Mystical Map
// =============================================================================

#[test]
fn amulet_of_reawakening_empty_discard_and_undo_checkpoint_rules() {
    // Empty discard -> still grants +1 hand limit bonus and remains undoable.
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    give_usable_token(&mut state, AMULET_OF_REAWAKENING);
    use_token(&mut state, &mut undo, AMULET_OF_REAWAKENING);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 1);
    assert!(undo.can_undo(), "empty discard Amulet must stay undoable");

    // discard.len() > 1 -> moves 1 random card to bottom of deck AND checkpoints undo.
    let mut state2 = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo2 = UndoStack::new();
    state2.players[0].discard = vec![CardId::from(CARD_RAGE), CardId::from(CARD_DETERMINATION)];
    let deck_before = state2.players[0].deck.len();
    give_usable_token(&mut state2, AMULET_OF_REAWAKENING);
    use_token(&mut state2, &mut undo2, AMULET_OF_REAWAKENING);
    assert_eq!(state2.players[0].discard.len(), 1);
    assert_eq!(state2.players[0].deck.len(), deck_before + 1);
    assert_eq!(state2.players[0].meditation_hand_limit_bonus, 1);
    assert!(!undo2.can_undo(), "random discard pick must checkpoint undo");
}

#[test]
fn mystical_map_reveals_tile_within_distance_3_for_zero_move_and_checkpoints_undo() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let tiles_before = state.map.tiles.len();
    state.players[0].move_points = 0;
    state.players[0].position = Some(HexCoord::new(0, 0));
    give_usable_token(&mut state, MYSTICAL_MAP);

    use_token(&mut state, &mut undo, MYSTICAL_MAP);
    if matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MysticalMapSlot { .. },
            ..
        }))
    ) {
        resolve_choice(&mut state, &mut undo, 0);
    }

    assert_eq!(state.map.tiles.len(), tiles_before + 1);
    assert_eq!(state.players[0].move_points, 0);
    assert!(!undo.can_undo(), "tile reveal must checkpoint undo");
}

// =============================================================================
// 6. Vampiric Chalice
// =============================================================================

#[test]
fn vampiric_chalice_caps_at_4_hand_wounds_per_combat_and_does_not_prevent_ko() {
    let mut state = setup_sot_game(42, vec![
        CARD_WOUND, CARD_WOUND, CARD_WOUND, CARD_WOUND, CARD_WOUND,
    ]);
    let mut undo = UndoStack::new();
    // Prior combat earlier this turn inflated enemies_defeated_this_turn.
    state.players[0].enemies_defeated_this_turn = 10;
    state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.completed_combat = Some(CompletedCombat {
        victory: true,
        enemies_defeated: 2,
        fame_gained: 4,
        wounds_taken: 0,
        knocked_out: true,
        volkare_outcome: None,
    });
    state.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);
    give_usable_token(&mut state, VAMPIRIC_CHALICE);

    use_token(&mut state, &mut undo, VAMPIRIC_CHALICE);
    let wounds_in_hand = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let wounds_in_discard = state.players[0]
        .discard
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_hand, 3, "must discard exactly 2 wounds (from completed_combat)");
    assert_eq!(wounds_in_discard, 2);
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 0);
    assert!(
        state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT),
        "Vampiric Chalice must NOT clear KNOCKED_OUT"
    );
}

// =============================================================================
// 7. Healing Herbs, Orb of Twilight, Staff of Concealment
// =============================================================================

#[test]
fn healing_herbs_non_interaction_errata_and_discard_wound_throw_away() {
    let mut state = setup_sot_game(42, vec![CARD_WOUND]);
    let mut undo = UndoStack::new();
    state.players[0].discard.push(CardId::from(CARD_WOUND));
    give_usable_token(&mut state, HEALING_HERBS);

    // Not interacting -> still usable per errata (Healing Hand, NoCombat).
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
    use_token(&mut state, &mut undo, HEALING_HERBS);

    // Pick option 1: Throw away Wound from discard pile.
    resolve_choice(&mut state, &mut undo, 1);
    assert!(state.players[0].discard.is_empty());
    assert_eq!(state.players[0].removed_cards.len(), 1);
    assert_eq!(state.players[0].removed_cards[0].as_str(), CARD_WOUND);
}

#[test]
fn orb_of_twilight_flips_source_die_and_recomputes_depletion() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    state.time_of_day = TimeOfDay::Day;
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from("d_gold"),
        color: ManaColor::Gold,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    give_usable_token(&mut state, ORB_OF_TWILIGHT);
    use_token(&mut state, &mut undo, ORB_OF_TWILIGHT);

    assert_eq!(state.source.dice[0].color, ManaColor::Black);
    assert!(state.source.dice[0].is_depleted, "Black die must be depleted during Day");
}

#[test]
fn staff_of_concealment_grants_move_2_and_ignore_rampaging_provoke() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    give_usable_token(&mut state, STAFF_OF_CONCEALMENT);
    use_token(&mut state, &mut undo, STAFF_OF_CONCEALMENT);

    assert_eq!(state.players[0].move_points, 2);
    assert!(crate::card_play::is_rule_active(
        &state,
        0,
        RuleOverride::IgnoreRampagingProvoke
    ));
    assert_free_action_flags_untouched(&state);
}

#[test]
fn cloak_of_shielding_blocks_effect_queue_take_wound_and_chalice_resolves_at_combat_end() {
    // 1. Cloak of Shielding negates a single TakeWound effect from the effect queue.
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    enter_combat(&mut state, &[ENEMY_DIGGERS], CombatPhase::Attack);
    give_usable_token(&mut state, CLOAK_OF_SHIELDING);
    use_token(&mut state, &mut undo, CLOAK_OF_SHIELDING);
    crate::effect_queue::continuation::run_effect(
        &mut state,
        0,
        crate::effect_queue::QueuedEffect {
            effect: CardEffect::TakeWound,
            source_card_id: None,
        },
        Vec::new(),
        crate::effect_queue::continuation::PendingChoiceAttribution::none(),
        Some(&mut undo),
    );
    assert!(
        !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "Cloak of Shielding must negate 1 TakeWound"
    );
    assert!(!state
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::IgnoreNextWound)));

    // 2. Vampiric Chalice activated during combat resolves in end_combat (capped at 4).
    let mut state2 = setup_sot_game(42, vec![
        CARD_WOUND, CARD_WOUND, CARD_WOUND, CARD_WOUND, CARD_WOUND,
    ]);
    let mut undo2 = UndoStack::new();
    enter_combat(&mut state2, &[ENEMY_DIGGERS], CombatPhase::AssignDamage);
    state2.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    give_usable_token(&mut state2, VAMPIRIC_CHALICE);
    use_token(&mut state2, &mut undo2, VAMPIRIC_CHALICE);
    assert!(state2
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::VampiricChalicePending)));
    let epoch = state2.action_epoch;
    apply_legal_action(&mut state2, &mut undo2, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    let wounds_in_hand = state2.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let wounds_in_discard = state2.players[0]
        .discard
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_in_hand, 4, "1 enemy defeated -> discard 1 wound from hand");
    assert_eq!(wounds_in_discard, 1);
    assert!(!state2
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::VampiricChalicePending)));
}

#[test]
fn amulet_single_discard_undoable_and_orb_ignores_taken_dice() {
    let mut state = setup_sot_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    state.players[0].discard = vec![CardId::from(CARD_RAGE)];
    give_usable_token(&mut state, AMULET_OF_REAWAKENING);
    use_token(&mut state, &mut undo, AMULET_OF_REAWAKENING);
    assert!(undo.can_undo(), "single-card discard Amulet is deterministic and undoable");
    assert_eq!(state.players[0].deck.last().map(|c| c.as_str()), Some(CARD_RAGE));

    let mut orb_state = setup_sot_game(42, vec![CARD_MARCH]);
    orb_state.source.dice = vec![SourceDie {
        id: SourceDieId::from("taken_black"),
        color: ManaColor::Black,
        is_depleted: false,
        taken_by_player_id: Some(orb_state.players[0].id.clone()),
    }];
    give_usable_token(&mut orb_state, ORB_OF_TWILIGHT);
    assert!(!enumerate_legal_actions(&orb_state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::UseFactionToken { token_id } if token_id.as_str() == ORB_OF_TWILIGHT)));
}

// =============================================================================
// 8. Combat Oracle (`combat_search.rs`)
// =============================================================================

#[test]
fn combat_oracle_finds_win_requiring_vial_of_toxin_or_ghostly_elixir() {
    // Rage basic (2) vs Prowlers (Armor 3): unwinnable without Vial of Toxin (+3 -> 5 >= 3).
    let mut state = setup_sot_game(42, vec![CARD_RAGE]);
    enter_combat(&mut state, &[ENEMY_PROWLERS], CombatPhase::Attack);
    give_usable_token(&mut state, VIAL_OF_TOXIN);
    let config = crate::combat_search::CombatSearchConfig {
        node_limit: 500,
        seed_rollouts: 0,
        ..Default::default()
    };
    let result = crate::combat_search::search_combat(&state, &config);
    assert!(
        result.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseFactionToken { token_id } if token_id.as_str() == VIAL_OF_TOXIN
        )),
        "Combat oracle must discover Vial of Toxin to defeat Prowlers"
    );

    // Rage basic (2) vs Orc Stonethrowers (Fortified, Armor 3) in RangedSiege with Ghostly Elixir + Vial.
    let mut state2 = setup_sot_game(42, vec![CARD_RAGE]);
    enter_combat(&mut state2, &[ENEMY_ORC_STONETHROWERS], CombatPhase::RangedSiege);
    give_usable_token(&mut state2, GHOSTLY_ELIXIR);
    give_usable_token(&mut state2, VIAL_OF_TOXIN);
    let result2 = crate::combat_search::search_combat(&state2, &config);
    assert!(
        result2.actions.iter().any(|a| matches!(
            a,
            LegalAction::UseFactionToken { token_id } if token_id.as_str() == GHOSTLY_ELIXIR
        )),
        "Combat oracle must discover Ghostly Elixir in RangedSiege"
    );
}
