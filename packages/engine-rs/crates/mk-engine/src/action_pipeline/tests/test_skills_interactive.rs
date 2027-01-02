use super::*;
use crate::legal_actions::enumerate_legal_actions;
use mk_data::cards::{CARD_MARCH, CARD_SPACE_BENDING, CARD_WOUND};
use mk_data::enemies::{
    ENEMY_CRYSTAL_SPRITES, ENEMY_DIGGERS, ENEMY_HYDRA, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS,
    ENEMY_SHADOW,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::{
    SKILL_ARYTHEA_POWER_OF_PAIN, SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_BRAEVALAR_NATURES_VENGEANCE,
    SKILL_GOLDYX_SOURCE_OPENING, SKILL_KRANG_CURSE, SKILL_KRANG_MANA_ENHANCEMENT,
    SKILL_NOROWAS_BONDS_OF_LOYALTY, SKILL_NOROWAS_PRAYER_OF_WEATHER, SKILL_TOVAK_MANA_OVERLOAD,
    SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_data::units::UNIT_PEASANTS;
use mk_data::tactics::TACTIC_THE_RIGHT_MOMENT;

// =========================================================================
// Interactive Skill tests
// =========================================================================

/// Helper: set up a 2-player game where player 0 has a specific skill and it's their turn.

/// Helper: activate a skill for player 0.

/// Helper: switch current player to player_1 (index 1).

// ---- Prayer of Weather ----

#[test]
fn prayer_of_weather_owner_terrain_cost_minus_2() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    // Owner should have Turn/SelfScope TerrainCost -2
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::TerrainCost {
            amount, minimum, ..
        } if *amount == -2 && *minimum == 1)
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Turn)
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
    ));
}

#[test]
fn prayer_of_weather_center_marker() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    // Should be recorded explicitly in interactive_skill_center with zero dummy TerrainCost(0) modifiers.
    assert_eq!(
        state.interactive_skill_center,
        vec![InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            owner_id: state.players[0].id.clone(),
            placement_turn: state.turn_number,
            payload: InteractiveSkillPayload::PrayerOfWeather,
        }]
    );
    assert!(!state.active_modifiers.iter().any(|m| {
        matches!(m.scope, mk_types::modifier::ModifierScope::OtherPlayers)
            || matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::TerrainCost { amount: 0, .. }
            )
    }));
}

#[test]
fn prayer_of_weather_skill_flipped() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    assert!(state.players[0].skill_flip_state.flipped_skills.iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER));
}

#[test]
fn prayer_of_weather_return_gives_minus_1() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    // Switch to player 1 and return it
    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        },
        epoch,
    ).unwrap();
    // Returner gets Turn/SelfScope TerrainCost -1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::TerrainCost {
            amount, minimum, ..
        } if *amount == -1 && *minimum == 1)
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Turn)
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
        && matches!(&m.source, mk_types::modifier::ModifierSource::Skill { player_id, .. }
            if player_id.as_str() == "player_1")
    ));
}

#[test]
fn prayer_of_weather_center_cleared_on_return() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        },
        epoch,
    ).unwrap();
    // Center placement should be cleared while leaving no OtherPlayers modifiers from player_0
    assert!(state.interactive_skill_center.is_empty());
    assert!(!state.active_modifiers.iter().any(|m|
        matches!(&m.scope, mk_types::modifier::ModifierScope::OtherPlayers)
        && matches!(&m.source, mk_types::modifier::ModifierSource::Skill { player_id, .. }
            if player_id.as_str() == "player_0")
    ));
}

// ---- Ritual of Pain ----

const CLIENT_WOUND_PILE_COUNT_KEY: &str = "woundPileCount";

fn assert_ritual_of_pain_in_center(state: &GameState) {
    use mk_types::modifier::{ModifierEffect, ModifierScope, RuleOverride};

    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN),
        "Ritual of Pain should be flipped face-down in center"
    );
    assert!(
        state.interactive_skill_center.iter().any(|p| {
            p.skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
                && p.owner_id == state.players[0].id
                && p.payload == InteractiveSkillPayload::RitualOfPain
        }),
        "Center should hold explicit RitualOfPain placement"
    );
    assert!(
        !state.active_modifiers.iter().any(|m| {
            matches!(m.scope, ModifierScope::OtherPlayers)
                || matches!(
                    &m.effect,
                    ModifierEffect::RuleOverride {
                        rule: RuleOverride::WoundsPlayableSideways
                    } | ModifierEffect::SidewaysValue {
                        for_wounds: true,
                        ..
                    }
                )
        }),
        "Placing Ritual of Pain must not push passive OtherPlayers or wound modifiers"
    );
}

fn assert_client_wound_pile_count(state: &GameState, expected: Option<u32>) {
    let client = crate::client_state::to_client_state(state, &state.players[0].id);
    assert_eq!(client.wound_pile_count, expected);
    let serialized = serde_json::to_value(&client).unwrap();
    assert_eq!(serialized[CLIENT_WOUND_PILE_COUNT_KEY], serde_json::json!(expected));
}

fn run_ritual_of_pain_choice(
    hand: Vec<&str>,
    initial_pile: Option<u32>,
    choice_index: usize,
) -> (GameState, UndoStack, Vec<LegalAction>, Vec<String>) {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    state.players[0].hand = hand.into_iter().map(CardId::from).collect();
    state.wound_pile_count = initial_pile;

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });

    let choice_actions = enumerate_legal_actions(&state, 0).actions;
    let client_options = crate::client_state::to_client_state(&state, &state.players[0].id)
        .players[0]
        .pending
        .as_ref()
        .expect("pending Ritual of Pain choice should be exposed to client")
        .options
        .clone();

    apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::ResolveChoice { choice_index }
    });

    (state, undo, choice_actions, client_options)
}

#[test]
fn ritual_of_pain_discard_0_wounds() {
    let (state, _undo, choice_actions, client_options) =
        run_ritual_of_pain_choice(vec![CARD_WOUND, CARD_MARCH], Some(10), 0);

    assert_eq!(
        choice_actions,
        vec![
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ]
    );
    assert_eq!(client_options, vec!["Skip", "Throw away 1 wound(s)"]);
    assert_eq!(state.wound_pile_count, Some(10));
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)]
    );
    assert!(state.players[0].discard.is_empty());
    assert_ritual_of_pain_in_center(&state);
    assert_client_wound_pile_count(&state, Some(10));
}

#[test]
fn ritual_of_pain_discard_1_wound() {
    let (state, _undo, choice_actions, client_options) =
        run_ritual_of_pain_choice(vec![CARD_WOUND, CARD_MARCH], Some(10), 1);

    assert_eq!(
        choice_actions,
        vec![
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ]
    );
    assert_eq!(client_options, vec!["Skip", "Throw away 1 wound(s)"]);
    assert_eq!(state.wound_pile_count, Some(11));
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert!(state.players[0].discard.is_empty());
    assert_ritual_of_pain_in_center(&state);
    assert_client_wound_pile_count(&state, Some(11));
}

#[test]
fn ritual_of_pain_discard_2_wounds() {
    let (state, _undo, choice_actions, client_options) = run_ritual_of_pain_choice(
        vec![CARD_WOUND, CARD_WOUND, CARD_WOUND, CARD_MARCH],
        Some(10),
        2,
    );

    assert_eq!(
        choice_actions,
        vec![
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
            LegalAction::ResolveChoice { choice_index: 2 },
        ]
    );
    assert_eq!(
        client_options,
        vec!["Skip", "Throw away 1 wound(s)", "Throw away 2 wound(s)"]
    );
    assert_eq!(state.wound_pile_count, Some(12));
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)]
    );
    assert!(state.players[0].discard.is_empty());
    assert_ritual_of_pain_in_center(&state);
    assert_client_wound_pile_count(&state, Some(12));
}

#[test]
fn ritual_of_pain_unlimited_wound_pile_remains_none() {
    let (default_state, _) =
        setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    assert_eq!(
        default_state.wound_pile_count, None,
        "Default game setup must keep wound_pile_count as None (unlimited)"
    );

    let (state_one, _undo1, _, _) =
        run_ritual_of_pain_choice(vec![CARD_WOUND, CARD_MARCH], None, 1);
    assert_eq!(state_one.wound_pile_count, None);
    assert_eq!(state_one.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert_ritual_of_pain_in_center(&state_one);
    assert_client_wound_pile_count(&state_one, None);

    let (state_two, _undo2, _, _) = run_ritual_of_pain_choice(
        vec![CARD_WOUND, CARD_WOUND, CARD_MARCH],
        None,
        2,
    );
    assert_eq!(state_two.wound_pile_count, None);
    assert_eq!(state_two.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert_ritual_of_pain_in_center(&state_two);
    assert_client_wound_pile_count(&state_two, None);
}

#[test]
fn ritual_of_pain_undo_restores_tracked_wound_pile_and_hand() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    let initial_hand = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
    ];
    state.players[0].hand = initial_hand.clone();
    state.wound_pile_count = Some(10);

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });
    assert_eq!(state.wound_pile_count, Some(10));

    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        choice_legal.actions,
        vec![
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
            LegalAction::ResolveChoice { choice_index: 2 },
            LegalAction::Undo,
        ]
    );
    apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::ResolveChoice { choice_index: 2 }
    });
    assert_eq!(state.wound_pile_count, Some(12));
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert_ritual_of_pain_in_center(&state);
    assert_client_wound_pile_count(&state, Some(12));

    // First Undo reverts the choice resolution (wound pile, hand, and center placement).
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::Undo));

    assert_eq!(state.wound_pile_count, Some(10));
    assert_eq!(state.players[0].hand, initial_hand);
    assert!(state.players[0].skill_flip_state.flipped_skills.is_empty());
    assert!(state.active_modifiers.is_empty());
    assert!(matches!(
        state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::Choice(ref c))
            if matches!(
                c.resolution,
                mk_types::pending::ChoiceResolution::RitualOfPainDiscard { max_wounds: 2 }
            )
    ));
    assert_client_wound_pile_count(&state, Some(10));

    // Second Undo reverts the skill activation itself.
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::Undo));

    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.wound_pile_count, Some(10));
    assert!(state.players[0].skill_cooldowns.used_this_round.is_empty());
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )));
}

#[test]
fn ritual_of_pain_center_modifiers() {
    for initial_pile in [Some(10), None] {
        let (mut state, mut undo) =
            setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
        state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // no wounds → skip to center
        state.wound_pile_count = initial_pile;

        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(
                action,
                LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
            )
        });

        assert!(!state.players[0].pending.has_active());
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
        assert!(state.players[0].discard.is_empty());
        assert_eq!(state.wound_pile_count, initial_pile);
        assert_ritual_of_pain_in_center(&state);
        assert_client_wound_pile_count(&state, initial_pile);
    }
}

#[test]
fn ritual_of_pain_return_wounds_sideways() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // no wounds
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });
    switch_to_player_1(&mut state);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
        },
        epoch,
    ).unwrap();
    // Returner gets Turn/SelfScope wound modifiers
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::WoundsPlayableSideways
        })
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Turn)
        && matches!(&m.source, mk_types::modifier::ModifierSource::Skill { player_id, .. }
            if player_id.as_str() == "player_1")
    ));
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::SidewaysValue {
            new_value, for_wounds, ..
        } if *new_value == 3 && *for_wounds)
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
        && matches!(&m.source, mk_types::modifier::ModifierSource::Skill { player_id, .. }
            if player_id.as_str() == "player_1")
    ));
}

// ---- Nature's Vengeance ----

/// Helper: set up a combat game with specified enemy ids for 2-player skill tests.

#[test]
fn natures_vengeance_attack_minus_1() {
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE, &[ENEMY_PROWLERS],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    // Single enemy → auto-apply. Should have EnemyStat Attack -1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat, amount, ..
        } if *stat == mk_types::modifier::EnemyStat::Attack && *amount == -1)
    ));
}

#[test]
fn natures_vengeance_grants_cumbersome() {
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE, &[ENEMY_PROWLERS],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::GrantEnemyAbility {
            ability
        } if *ability == EnemyAbilityType::Cumbersome)
    ));
}

#[test]
fn natures_vengeance_cumbersome_spend_move() {
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE, &[ENEMY_PROWLERS],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    // Player needs move points + correct combat phase to spend on cumbersome
    state.players[0].move_points = 2;
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let enemy_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::SpendMoveOnCumbersome { enemy_instance_id }
            if *enemy_instance_id == enemy_id)
    ));
}

#[test]
fn natures_vengeance_excludes_summoners() {
    use mk_data::enemies::ENEMY_DRAGON_SUMMONER;

    for summoner in [ENEMY_ORC_SUMMONERS, ENEMY_DRAGON_SUMMONER] {
        let (state, _undo) = setup_two_player_combat_with_skill(
            Hero::Braevalar,
            SKILL_BRAEVALAR_NATURES_VENGEANCE,
            &[summoner],
        );
        // Summoners (top-level or per-attack like Dragon Summoner) → should NOT show UseSkill
        let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert!(
            !actions.actions.iter().any(|a| matches!(
                a,
                LegalAction::UseSkill { skill_id }
                    if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE
            )),
            "Nature's Vengeance must exclude summoner {summoner}"
        );
    }
}

#[test]
fn natures_vengeance_allows_arcane_immune() {
    // shadow has ArcaneImmunity — NV should still target it
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE, &[ENEMY_SHADOW],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    // Auto-apply (single enemy). Should have the modifiers
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::EnemyStat {
            stat, amount, ..
        } if *stat == mk_types::modifier::EnemyStat::Attack && *amount == -1)
    ));
}

#[test]
fn natures_vengeance_multi_attack_targets_single_attack() {
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar,
        SKILL_BRAEVALAR_NATURES_VENGEANCE,
        &[ENEMY_HYDRA],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    assert!(
        state.players[0].pending.has_active(),
        "Multi-attack enemy (Hydra) must prompt for which attack index to reduce"
    );
    assert!(
        state.interactive_skill_center.is_empty(),
        "Token must not be placed in center until attack index selection completes"
    );
    let client = crate::client_state::to_client_state(&state, &state.players[0].id);
    assert_eq!(
        client.players[0].pending.as_ref().unwrap().options,
        vec!["Target attack 1", "Target attack 2", "Target attack 3"]
    );

    resolve_choice(&mut state, &mut undo, 1);
    assert!(!state.players[0].pending.has_active());
    assert!(
        state.interactive_skill_center.iter().any(|p| {
            p.skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE
                && p.owner_id == state.players[0].id
                && p.payload == InteractiveSkillPayload::NaturesVengeance
        }),
        "Token must be placed in center after attack index selection"
    );

    let combat = state.combat.as_ref().unwrap();
    let enemy = &combat.enemies[0];
    let def = crate::combat_resolution::enemy_definition(enemy).unwrap();
    let pid = &state.players[0].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, enemy, def, 0, &state.active_modifiers, pid).damage,
        2,
        "Unselected attack 0 must remain at printed damage 2"
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, enemy, def, 1, &state.active_modifiers, pid).damage,
        1,
        "Selected attack 1 must be reduced from 2 to 1"
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, enemy, def, 2, &state.active_modifiers, pid).damage,
        2,
        "Unselected attack 2 must remain at printed damage 2"
    );
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::GrantEnemyAbility {
                ability: EnemyAbilityType::Cumbersome
            }
        )
    }));

    // Undo reverts both modifier and center placement cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.players[0].pending.has_active());
    assert!(state.interactive_skill_center.is_empty());
    assert!(state.active_modifiers.is_empty());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(!state.players[0].pending.has_active());
    assert!(state.interactive_skill_center.is_empty());
    assert!(state.active_modifiers.is_empty());
    assert!(state.players[0].skill_flip_state.flipped_skills.is_empty());
}

#[test]
fn natures_vengeance_multi_enemy_with_summoner_and_multi_attack_selection() {
    // Orc Summoners (excluded) + Prowlers (1 attack) + Hydra (3 attacks) -> prompts for Prowlers vs Hydra,
    // then selecting Hydra prompts for attack index, reduces only chosen attack, and places in center.
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar,
        SKILL_BRAEVALAR_NATURES_VENGEANCE,
        &[ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_HYDRA],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let legal = enumerate_legal_actions(&state, 0).actions;
    assert_eq!(legal.len(), 2, "Only Prowlers and Hydra should be eligible (Summoner excluded)");

    // Select Hydra (index 1)
    resolve_choice(&mut state, &mut undo, 1);
    assert!(
        state.players[0].pending.has_active(),
        "Selecting multi-attack Hydra should prompt for attack index"
    );
    assert!(state.interactive_skill_center.is_empty());

    // Select attack index 0
    resolve_choice(&mut state, &mut undo, 0);
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.interactive_skill_center.len(), 1);

    let combat = state.combat.as_ref().unwrap();
    let hydra = &combat.enemies[2];
    let def = crate::combat_resolution::enemy_definition(hydra).unwrap();
    let pid = &state.players[0].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, hydra, def, 0, &state.active_modifiers, pid).damage,
        1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, hydra, def, 1, &state.active_modifiers, pid).damage,
        2
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, hydra, def, 2, &state.active_modifiers, pid).damage,
        2
    );
}

#[test]
fn natures_vengeance_return_multi_attack_other_player_and_solo_next_turn() {
    // 1. Multiplayer return by player 1 against Hydra
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar,
        SKILL_BRAEVALAR_NATURES_VENGEANCE,
        &[ENEMY_PROWLERS],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    state.combat = None;
    switch_to_player_1(&mut state);
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(
        ENEMY_HYDRA,
        1,
    ))];
    crate::combat::execute_enter_combat(&mut state, 1, &tokens, false, None, Default::default())
        .unwrap();

    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE)
    });
    assert!(state.interactive_skill_center.is_empty());
    assert!(state.players[1].pending.has_active());
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 2 }
    });
    assert!(!state.players[1].pending.has_active());

    let combat = state.combat.as_ref().unwrap();
    let enemy = &combat.enemies[0];
    let def = crate::combat_resolution::enemy_definition(enemy).unwrap();
    let p1_id = &state.players[1].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, enemy, def, 0, &state.active_modifiers, p1_id).damage,
        2
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, enemy, def, 1, &state.active_modifiers, p1_id).damage,
        2
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(combat, enemy, def, 2, &state.active_modifiers, p1_id).damage,
        1
    );
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::GrantEnemyAbility {
                ability: EnemyAbilityType::Cumbersome
            }
        ) && m.created_by_player_id == *p1_id
    }));

    // 2. Solo next-turn return against Hydra
    let (mut solo, mut solo_undo) = setup_combat_with_skill(
        Hero::Braevalar,
        SKILL_BRAEVALAR_NATURES_VENGEANCE,
        &[ENEMY_PROWLERS],
    );
    activate_skill(&mut solo, &mut solo_undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    solo.combat = None;
    solo.active_modifiers.clear();
    solo.turn_number += 1;
    let hydra_tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(
        ENEMY_HYDRA,
        1,
    ))];
    crate::combat::execute_enter_combat(&mut solo, 0, &hydra_tokens, false, None, Default::default())
        .unwrap();

    apply_enumerated(&mut solo, &mut solo_undo, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE)
    });
    assert!(solo.players[0].pending.has_active());
    resolve_choice(&mut solo, &mut solo_undo, 1);
    assert!(!solo.players[0].pending.has_active());

    let s_combat = solo.combat.as_ref().unwrap();
    let s_enemy = &s_combat.enemies[0];
    let s_def = crate::combat_resolution::enemy_definition(s_enemy).unwrap();
    let s_pid = &solo.players[0].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(s_combat, s_enemy, s_def, 0, &solo.active_modifiers, s_pid).damage,
        2
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(s_combat, s_enemy, s_def, 1, &solo.active_modifiers, s_pid).damage,
        1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(s_combat, s_enemy, s_def, 2, &solo.active_modifiers, s_pid).damage,
        2
    );
}

#[test]
fn natures_vengeance_center_no_penalty_for_other_player() {
    let (mut state, mut undo) = setup_two_player_combat_with_skill(
        Hero::Braevalar,
        SKILL_BRAEVALAR_NATURES_VENGEANCE,
        &[ENEMY_PROWLERS],
    );
    activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_NATURES_VENGEANCE);

    assert!(
        state.interactive_skill_center.iter().any(|p| {
            p.skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE
                && p.owner_id == state.players[0].id
                && p.payload == InteractiveSkillPayload::NaturesVengeance
        }),
        "Nature's Vengeance must sit in center"
    );
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.scope, mk_types::modifier::ModifierScope::OtherPlayers)),
        "Co-op Nature's Vengeance must emit zero OtherPlayers penalty modifiers"
    );

    // Another player entering combat while Nature's Vengeance is in center faces normal printed attack.
    state.combat = None;
    switch_to_player_1(&mut state);
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(
        ENEMY_PROWLERS,
        1,
    ))];
    crate::combat::execute_enter_combat(&mut state, 1, &tokens, false, None, Default::default())
        .unwrap();
    let combat = state.combat.as_ref().unwrap();
    let enemy = &combat.enemies[0];
    let def = crate::combat_resolution::enemy_definition(enemy).unwrap();
    let p1_id = &state.players[1].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            enemy,
            def,
            0,
            &state.active_modifiers,
            p1_id
        )
        .damage,
        4,
        "Other player must face Prowlers' normal printed attack 4 with zero +1 penalty"
    );
}

// ---- Infrastructure ----

#[test]
fn interactive_skill_cooldown() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    // Skill in used_this_round → should not be usable again
    assert!(state.players[0].skill_cooldowns.used_this_round.iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER));
}

#[test]
fn interactive_skill_not_available_when_flipped() {
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    // Pre-flip the skill
    state.players[0].skill_flip_state.flipped_skills.push(
        mk_types::ids::SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER)
    );
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::UseSkill { skill_id }
            if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    ));
}

#[test]
fn returnable_skill_not_shown_for_owner() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    // Owner (player 0) should NOT see ReturnInteractiveSkill
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { .. })
    ));
    // But player 1 should
    switch_to_player_1(&mut state);
    let actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    ));
}

// =========================================================================
// Step 2: Block returns after last turn
// =========================================================================

#[test]
fn cannot_return_skill_after_last_turn_complete() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    // Simulate: player_0 announced end of round, player_1 took their final turn.
    // Now player_1's last turn is over (not in players_with_final_turn).
    state.end_of_round_announced_by = Some(mk_types::ids::PlayerId::from("player_0"));
    state.players_with_final_turn.clear(); // Both final turns done

    // Player 1 should NOT be able to return the skill
    let actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { .. })
    ), "Should not be able to return skill after last turn is over");
}

#[test]
fn can_return_skill_during_final_turn() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    // Player_0 announced end of round, player_1 still has final turn.
    state.end_of_round_announced_by = Some(mk_types::ids::PlayerId::from("player_0"));
    state.players_with_final_turn = vec![mk_types::ids::PlayerId::from("player_1")];

    // Switch to player 1's turn
    switch_to_player_1(&mut state);
    let actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    ), "Should be able to return skill during final turn");
}

#[test]
fn announcer_cannot_return_after_their_turn_ends() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    // Player 0 activates prayer, then switch to player_1 who also has a skill
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    // Player 1 announced end of round (so they still need to end their turn,
    // but after they do, they can't return).
    state.end_of_round_announced_by = Some(mk_types::ids::PlayerId::from("player_1"));
    state.players_with_final_turn = vec![mk_types::ids::PlayerId::from("player_0")];

    // Switch to player_0's final turn — player_1 is done (they announced, not in final_turn list)
    state.current_player_index = 0;
    let actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { .. })
    ), "Announcer should not be able to return skills after announcing");
}

// =========================================================================
// Step 3: Interactive skills returnable out-of-turn
// =========================================================================

#[test]
fn non_active_player_can_return_prayer_of_weather() {
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    // Player 0 is current player. Player 1 should be able to return out-of-turn.
    assert_eq!(state.current_player_index, 0);
    let actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    ), "Non-active player should be able to return interactive skill out-of-turn");
}

#[test]
fn non_active_player_can_return_ritual_of_pain() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // no wounds → skip directly to center
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });

    // Player 1 should see return option out-of-turn
    assert_eq!(state.current_player_index, 0);
    let actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN)
    ), "Non-active player should be able to return Ritual of Pain out-of-turn");
}

#[test]
fn natures_vengeance_gated_on_active_combat_participation() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH); 2];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
    state.players[1].hand = vec![CardId::from(CARD_MARCH); 2];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 5];

    let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: skill_id.clone(),
    };
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &skill_id,
        InteractiveSkillPayload::NaturesVengeance,
    );

    // Outside combat: return should NOT be available (requires combat)
    assert!(state.combat.is_none());
    let p1_outside = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(
        !p1_outside.actions.contains(&return_action),
        "Should NOT see return outside combat for natures_vengeance"
    );

    // During Player 0's combat: non-active Player 1 must NOT see or execute return
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    assert!(state.combat.is_some());
    let p1_other_combat = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(
        !p1_other_combat.actions.contains(&return_action),
        "Non-active player must NOT see ReturnInteractiveSkill for natures_vengeance during another player's combat"
    );
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &return_action,
            p1_other_combat.epoch,
        )
        .is_err(),
        "Applying ReturnInteractiveSkill for natures_vengeance out of turn must be rejected"
    );
    assert_eq!(state.interactive_skill_center.len(), 1);

    // In Player 1's own combat with an eligible enemy: return IS available
    state.combat = None;
    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.current_player_index, 1);
    crate::combat::execute_enter_combat(&mut state, 1, &tokens, false, None, Default::default())
        .unwrap();
    assert!(
        enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new())
            .actions
            .contains(&return_action),
        "Active combatant with eligible enemy should see ReturnInteractiveSkill for natures_vengeance"
    );
}

#[test]
fn natures_vengeance_return_blocks_bystander_in_three_player_normal_combat() {
    const TEST_PLAYER_2: &str = "player_2";

    let (mut state, _undo) =
        setup_two_player_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let mut p2 = state.players[1].clone();
    p2.id = PlayerId::from(TEST_PLAYER_2);
    p2.hero = Hero::Arythea;
    p2.skills.clear();
    state.players.push(p2);
    state.turn_order.push(PlayerId::from(TEST_PLAYER_2));
    state.source.dice.clear();

    let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: skill_id.clone(),
    };
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &skill_id,
        InteractiveSkillPayload::NaturesVengeance,
    );

    // Seat 1 enters normal 2-enemy combat (enemy_assignments == None).
    state.current_player_index = 1;
    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
    ];
    crate::combat::execute_enter_combat(&mut state, 1, &tokens, false, None, Default::default())
        .unwrap();
    assert!(state.combat.as_ref().unwrap().enemy_assignments.is_none());

    let mut undo = UndoStack::new();
    undo.save(&state);
    assert!(!undo.is_checkpoint_active());

    // Bystander Seat 2 must NOT see return, and direct execution must fail without checkpointing Seat 1.
    let p2_legal = enumerate_legal_actions_with_undo(&state, 2, &undo);
    assert!(
        !p2_legal.actions.contains(&return_action),
        "Bystander Seat 2 must not see ReturnInteractiveSkill for natures_vengeance"
    );
    assert!(
        apply_legal_action(&mut state, &mut undo, 2, &return_action, p2_legal.epoch).is_err(),
        "Bystander Seat 2 direct ReturnInteractiveSkill must return Err"
    );
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert!(!state.players[2].pending.has_active());
    assert!(
        !undo.is_checkpoint_active(),
        "Rejected bystander ReturnInteractiveSkill must not checkpoint Seat 1's UndoStack"
    );

    // Active fighter Seat 1 still sees and can execute return, receiving the 2-enemy target choice.
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(p1_legal.actions.contains(&return_action));
    apply_legal_action(&mut state, &mut undo, 1, &return_action, p1_legal.epoch).unwrap();
    assert!(state.interactive_skill_center.is_empty());
    assert!(!state.players[2].pending.has_active());
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(
                c.resolution,
                mk_types::pending::ChoiceResolution::NaturesVengeanceTarget {
                    ref eligible_enemy_ids,
                    is_return: true,
                } if eligible_enemy_ids.len() == 2
            )
    ));
}

#[test]
fn natures_vengeance_return_pvp_gates_phase_turn_and_unwounded_units() {
    use mk_types::hex::HexCoord;
    use mk_types::ids::{UnitId, UnitInstanceId};
    use mk_types::modifier::{EnemyStat, ModifierEffect, ModifierSource};

    const TEST_PLAYER_2: &str = "player_2";
    const UNIT_INST_P2: &str = "unit_p2";

    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let mut p2 = state.players[1].clone();
    p2.id = PlayerId::from(TEST_PLAYER_2);
    p2.hero = Hero::Arythea;
    p2.skills.clear();
    state.players.push(p2);
    state.turn_order.push(PlayerId::from(TEST_PLAYER_2));
    state.source.dice.clear();

    let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: skill_id.clone(),
    };
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &skill_id,
        InteractiveSkillPayload::NaturesVengeance,
    );

    state.players[2].units.push(mk_types::state::PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INST_P2),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    // Start PvP combat: Seat 1 attacks Seat 2 while Seat 0 owns Nature's Vengeance in center.
    state.current_player_index = 1;
    crate::pvp::enter_pvp_combat(
        &mut state,
        1,
        2,
        HexCoord::new(1, 0),
        Some(HexCoord::new(0, 0)),
        false,
    );
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::DefenderAttendance
    );

    // 1. DefenderAttendance blocks defender, aggressor, and bystander alike.
    for player_idx in [0usize, 1, 2] {
        let legal = enumerate_legal_actions_with_undo(&state, player_idx, &undo);
        assert!(
            !legal.actions.contains(&return_action),
            "Player {player_idx} must not see ReturnInteractiveSkill during PvP DefenderAttendance"
        );
        assert!(
            apply_legal_action(&mut state, &mut undo, player_idx, &return_action, legal.epoch)
                .is_err(),
            "Player {player_idx} direct ReturnInteractiveSkill must fail during PvP DefenderAttendance"
        );
    }
    assert_eq!(state.interactive_skill_center.len(), 1);

    // Move into Melee with Seat 1 active.
    let p1_id = state.players[1].id.clone();
    {
        let pvp = state.pvp_combat.as_deref_mut().unwrap();
        pvp.phase = PvpCombatPhase::Melee;
        pvp.sub_phase = PvpSubPhase::Attack;
        pvp.current_attacker_id = Some(p1_id);
    }

    // 2. Inactive combatant Seat 2 cannot return during Seat 1's turn.
    let p2_inactive = enumerate_legal_actions_with_undo(&state, 2, &undo);
    assert!(!p2_inactive.actions.contains(&return_action));
    assert!(
        apply_legal_action(&mut state, &mut undo, 2, &return_action, p2_inactive.epoch).is_err()
    );

    // 3. Active Seat 1 cannot return when opponent has 0 unwounded units.
    state.players[2].units[0].wounded = true;
    let p1_no_targets = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(!p1_no_targets.actions.contains(&return_action));
    assert!(
        apply_legal_action(&mut state, &mut undo, 1, &return_action, p1_no_targets.epoch).is_err()
    );
    assert_eq!(state.interactive_skill_center.len(), 1);

    // 4. With an unwounded opponent unit, active Seat 1 sees and executes the return.
    state.players[2].units[0].wounded = false;
    let p1_ready = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(p1_ready.actions.contains(&return_action));
    apply_legal_action(&mut state, &mut undo, 1, &return_action, p1_ready.epoch).unwrap();
    assert!(state.interactive_skill_center.is_empty());
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            &m.source,
            ModifierSource::Skill { skill_id, player_id }
                if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE
                    && player_id.as_str() == TEST_PLAYER_1
        ) && matches!(
            &m.scope,
            mk_types::modifier::ModifierScope::OneEnemy { enemy_id } if enemy_id == UNIT_INST_P2
        ) && matches!(
            m.effect,
            ModifierEffect::EnemyStat {
                stat: EnemyStat::Attack,
                amount: -1,
                ..
            }
        )
    }));
}

#[test]
fn natures_vengeance_return_requires_eligible_pve_enemy() {
    let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: skill_id.clone(),
    };

    for (label, enemy_const, mark_defeated, mark_hidden) in [
        ("summoner-only", ENEMY_ORC_SUMMONERS, false, false),
        ("defeated-only", ENEMY_PROWLERS, true, false),
        ("hidden-only", ENEMY_PROWLERS, false, true),
    ] {
        let (mut state, mut undo) =
            setup_two_player_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE);
        state.source.dice.clear();
        crate::skills::skills_interactive::place_skill_in_center(
            &mut state,
            0,
            &skill_id,
            InteractiveSkillPayload::NaturesVengeance,
        );
        switch_to_player_1(&mut state);
        let tokens = vec![EnemyTokenId::from(format_enemy_token_id(enemy_const, 1))];
        crate::combat::execute_enter_combat(
            &mut state,
            1,
            &tokens,
            false,
            None,
            Default::default(),
        )
        .unwrap();
        let enemy = &mut state.combat.as_mut().unwrap().enemies[0];
        enemy.is_defeated = mark_defeated;
        enemy.is_summoner_hidden = mark_hidden;

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            !legal.actions.contains(&return_action),
            "Active fighter must not see ReturnInteractiveSkill in {label} PvE combat"
        );
        assert!(
            apply_legal_action(&mut state, &mut undo, 1, &return_action, legal.epoch).is_err(),
            "Direct ReturnInteractiveSkill must fail in {label} PvE combat"
        );
        assert_eq!(
            state.interactive_skill_center.len(),
            1,
            "Center placement must remain intact on rejected {label} return"
        );
    }
}

// =========================================================================
// Ritual of Pain: no passive sideways wound buff for EITHER player until returned
// =========================================================================

#[test]
fn ritual_of_pain_wounds_not_playable_sideways_until_returned() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // no wounds → skip to center
    state.players[1].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });

    assert_ritual_of_pain_in_center(&state);

    // Give Arythea (owner) a wound as well.
    state.players[0].hand.push(CardId::from(CARD_WOUND));

    // Neither owner (player 0) nor other player (player 1) gets WoundsPlayableSideways before returning.
    for player_idx in [0usize, 1usize] {
        assert!(
            !crate::card_play::is_rule_active(
                &state,
                player_idx,
                mk_types::modifier::RuleOverride::WoundsPlayableSideways,
            ),
            "WoundsPlayableSideways must NOT be active for player {player_idx} before Ritual of Pain is returned",
        );
        let sw_val = crate::card_play::get_effective_sideways_value(
            &state,
            player_idx,
            true,
            mk_types::enums::DeedCardType::Wound,
            None,
        );
        assert_eq!(
            sw_val, 0,
            "Wound sideways value must be 0 for player {player_idx} before Ritual of Pain is returned"
        );
    }

    // Play March and end player 0's turn via real EndTurn so player 1 becomes active.
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.current_player_index, 1);

    // Ensure player 1 has a wound in hand and cannot play it sideways BEFORE returning Ritual of Pain.
    state.players[1].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    let before_return = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        !before_return.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_WOUND
        )),
        "Player 1 must not be able to play wounds sideways before returning Ritual of Pain"
    );

    // Return Ritual of Pain → NOW player 1 can play wounds sideways for value 3.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });
    let after_return = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        after_return.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_WOUND
        )),
        "Player 1 should be able to play wounds sideways after returning Ritual of Pain"
    );
    assert_eq!(
        crate::card_play::get_effective_sideways_value(
            &state,
            1,
            true,
            mk_types::enums::DeedCardType::Wound,
            None,
        ),
        3
    );
}

#[test]
fn ritual_of_pain_returner_consumed_after_one_wound() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.current_player_index, 1);

    state.players[1].hand = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
    ];
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });

    // 1st Wound plays sideways for 3 and consumes the returner bonus.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_WOUND
        )
    });
    assert_eq!(state.players[1].move_points, 3);

    // 2nd Wound cannot be played sideways.
    let after_first = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        !after_first.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_WOUND
        )),
        "2nd Wound must not be playable sideways after Ritual of Pain returner bonus is consumed"
    );
}

#[test]
fn ritual_of_pain_returner_and_power_of_pain_consume_winning_first() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_POWER_OF_PAIN));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.current_player_index, 1);

    state.players[1].hand = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
    ];

    // Activate Power of Pain (2) AND return Ritual of Pain (3).
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POWER_OF_PAIN
        )
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });

    // 1st Wound plays sideways for 3 -> consumes Ritual of Pain only, leaving Power of Pain intact.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_WOUND
        )
    });
    assert_eq!(state.players[1].move_points, 3);

    // 2nd Wound plays sideways for 2 -> consumes Power of Pain.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Move,
                ..
            } if card_id.as_str() == CARD_WOUND
        )
    });
    assert_eq!(state.players[1].move_points, 5);

    // 3rd Wound cannot be played sideways.
    let after_second = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        !after_second.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_WOUND
        )),
        "3rd Wound must not be playable sideways after both Ritual of Pain and Power of Pain are consumed"
    );
}

// =========================================================================
// Solo interactive skill self-return
// =========================================================================

/// Helper: set up a solo game with a skill (uses create_solo_game → has dummy_player).
/// Simulates advancing to the next turn by calling advance_turn_pub.
fn solo_advance_turn(state: &mut GameState) {
    // Reset turn state for current player before advancing
    let player_idx = state.current_player_index as usize;
    crate::end_turn::advance_turn_pub(state, player_idx);
}

#[test]
fn solo_self_return_available_next_turn() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    // On the same turn, return should NOT be available (owner == self, same turn)
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { .. })
    ), "Should NOT be able to self-return on the same turn");

    // Advance to next turn
    solo_advance_turn(&mut state);

    // Now return should be available
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    ), "Should be able to self-return on the next turn in solo");
}

#[test]
fn solo_self_return_not_available_same_turn() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { .. })
    ), "Should NOT see self-return on the same turn");
}

#[test]
fn solo_self_return_expired_after_window() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    // Turn 0 → Turn 1: returnable; Turn 1 → Turn 2: expired (turn_number > placement_turn + 1).
    solo_advance_turn(&mut state);
    assert_eq!(state.interactive_skill_center.len(), 1);
    solo_advance_turn(&mut state);

    assert!(
        state.interactive_skill_center.is_empty(),
        "Center placements should be expired after solo return window passes"
    );

    // And return should not be available
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { .. })
    ), "Should NOT see self-return after return window expires");
}

#[test]
fn solo_self_return_grants_terrain_cost_benefit() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    solo_advance_turn(&mut state);

    // Return the skill
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        },
        epoch,
    ).unwrap();

    // Returner (self) gets Turn/SelfScope TerrainCost -1
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::TerrainCost {
            amount, minimum, ..
        } if *amount == -1 && *minimum == 1)
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Turn)
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
    ), "Solo self-return of Prayer of Weather should grant TerrainCost -1");
}

#[test]
fn solo_ritual_of_pain_self_return() {
    let (mut state, mut undo) = setup_with_skill(Hero::Arythea, SKILL_ARYTHEA_RITUAL_OF_PAIN);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // no wounds → skip to center
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN
        )
    });
    solo_advance_turn(&mut state);

    // Return the skill
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
        },
        epoch,
    ).unwrap();

    // Returner gets WoundsPlayableSideways + SidewaysValue(3)
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::WoundsPlayableSideways
        })
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
        && matches!(&m.duration, mk_types::modifier::ModifierDuration::Turn)
    ), "Solo self-return of Ritual of Pain should grant WoundsPlayableSideways");

    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::SidewaysValue {
            new_value, for_wounds, ..
        } if *new_value == 3 && *for_wounds)
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
    ), "Solo self-return of Ritual of Pain should grant SidewaysValue(3)");
}

#[test]
fn solo_mana_enhancement_available_next_turn() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH
        )
    });

    // Same turn: NOT available
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_KRANG_MANA_ENHANCEMENT)
    ), "Mana Enhancement return should NOT be available on same turn");

    // End turn via real EndTurn
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    // Next turn: available
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_KRANG_MANA_ENHANCEMENT)
    ), "Mana Enhancement return should be available on next turn in solo");
}

#[test]
fn solo_mana_enhancement_expired_after_window() {
    let (mut state, mut undo) = setup_with_skill(Hero::Krang, SKILL_KRANG_MANA_ENHANCEMENT);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH
        )
    });

    // End Turn 0 -> Turn 1 (still in center), then play March and end Turn 1 -> Turn 2 (expired).
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.interactive_skill_center.len(), 1);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH
        )
    });
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    assert!(
        state.interactive_skill_center.is_empty(),
        "Mana Enhancement should be expired after return window passes"
    );
}

#[test]
fn time_bending_expires_center_skills() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].skills.extend([
        SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
        SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
    ]);
    state.players[0].hand = vec![CardId::from(CARD_SPACE_BENDING), CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
    // Blue + Black mana to power Space Bending (Time Bending) at Night.
    state.players[0].pure_mana.extend([
        ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ]);

    // Place Prayer of Weather, Mana Overload, Source Opening, and trigger Mana Enhancement via Time Bending.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_MANA_OVERLOAD)
    });
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::ResolveChoice { choice_index: 0 });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING
        )
    });
    assert_eq!(state.interactive_skill_center.len(), 4);

    // End turn via real EndTurn — Time Bending grants consecutive turn and expires all owned placements.
    let turn_before = state.turn_number;
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.turn_number, turn_before + 1);
    assert!(
        state.players[0].flags.contains(PlayerFlags::IS_TIME_BENT_TURN),
        "player 0 should now be on the Time Bending extra turn"
    );
    assert!(
        state.interactive_skill_center.is_empty(),
        "Time Bending must expire all center placements owned by the active player"
    );
}

#[test]
fn multiplayer_return_still_works_after_solo_changes() {
    // Regression: ensure multiplayer return is unaffected by the solo changes
    let (mut state, mut undo) = setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    activate_skill(&mut state, &mut undo, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    switch_to_player_1(&mut state);

    // Player 1 should see return option
    let actions = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
    assert!(actions.actions.iter().any(|a|
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id }
            if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    ), "Multiplayer return should still work");

    // Execute the return
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: mk_types::ids::SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        },
        epoch,
    ).unwrap();

    // Player 1 gets the benefit
    assert!(state.active_modifiers.iter().any(|m|
        matches!(&m.effect, mk_types::modifier::ModifierEffect::TerrainCost {
            amount, ..
        } if *amount == -1)
        && matches!(&m.scope, mk_types::modifier::ModifierScope::SelfScope)
    ), "Multiplayer return benefit should be granted");
}

// =========================================================================
// Explicit interactive skill center behavioral test matrix (#1228)
// =========================================================================

const DIE_0: &str = "die_0";
const DIE_1: &str = "die_1";
const TEST_PLAYER_0: &str = "player_0";
const TEST_PLAYER_1: &str = "player_1";

fn play_march_and_end_turn(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    apply_enumerated_for(state, undo, player_idx, |a| {
        matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH
        )
    });
    apply_enumerated_for(state, undo, player_idx, |a| {
        matches!(a, LegalAction::EndTurn)
    });
}

fn has_return_action(state: &GameState, undo: &UndoStack, player_idx: usize, skill_id: &str) -> bool {
    enumerate_legal_actions_with_undo(state, player_idx, undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ReturnInteractiveSkill { skill_id: sid } if sid.as_str() == skill_id))
}

#[test]
fn solo_two_placements_on_different_turns_have_independent_windows() {
    let (mut state, mut undo) = setup_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state
        .players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN));
    state.players[0].hand = vec![CardId::from(CARD_MARCH); 3];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 12];

    // Turn 0: place Prayer of Weather (placement_turn = 0). Not returnable on same turn.
    assert_eq!(state.turn_number, 0);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    });
    assert!(!has_return_action(&state, &undo, 0, SKILL_NOROWAS_PRAYER_OF_WEATHER));

    // End Turn 0 → Turn 1
    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.turn_number, 1);

    // Turn 1: Prayer of Weather is returnable; place Ritual of Pain (placement_turn = 1).
    assert!(has_return_action(&state, &undo, 0, SKILL_NOROWAS_PRAYER_OF_WEATHER));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN)
    });
    // Placing Skill B on turn 1 must NOT overwrite Skill A's turn-0 window.
    assert!(has_return_action(&state, &undo, 0, SKILL_NOROWAS_PRAYER_OF_WEATHER));
    assert!(!has_return_action(&state, &undo, 0, SKILL_ARYTHEA_RITUAL_OF_PAIN));

    // End Turn 1 → Turn 2: Skill A expires (2 > 0 + 1); only Skill B is returnable (2 == 1 + 1).
    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.turn_number, 2);
    assert!(!has_return_action(&state, &undo, 0, SKILL_NOROWAS_PRAYER_OF_WEATHER));
    assert!(has_return_action(&state, &undo, 0, SKILL_ARYTHEA_RITUAL_OF_PAIN));
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert_eq!(
        state.interactive_skill_center[0].skill_id.as_str(),
        SKILL_ARYTHEA_RITUAL_OF_PAIN
    );

    // End Turn 2 → Turn 3: Skill B expires (3 > 1 + 1).
    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.turn_number, 3);
    assert!(!has_return_action(&state, &undo, 0, SKILL_ARYTHEA_RITUAL_OF_PAIN));
    assert!(state.interactive_skill_center.is_empty());
}

#[test]
fn zero_dummy_modifiers_and_out_of_turn_return_preserves_owner_modifiers() {
    use mk_types::modifier::{EnemyStat, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride};

    // 1. Placing Prayer of Weather, Mana Enhancement, Source Opening, Ritual of Pain, and
    //    Mana Overload pushes zero TerrainCost(0) and zero OtherPlayers modifiers.
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.source.dice.clear();
    state.players[0].skills.extend([
        SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
        SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
        SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
    ]);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_RITUAL_OF_PAIN)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_MANA_OVERLOAD)
    });
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::ResolveChoice { choice_index: 0 });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });

    assert_eq!(state.interactive_skill_center.len(), 5);
    assert!(
        !state.active_modifiers.iter().any(|m| {
            matches!(m.scope, ModifierScope::OtherPlayers)
                || matches!(m.effect, ModifierEffect::TerrainCost { amount: 0, .. })
                || matches!(
                    m.effect,
                    ModifierEffect::RuleOverride {
                        rule: RuleOverride::WoundsPlayableSideways
                    }
                )
        }),
        "Non-Nature's-Vengeance placements must push zero dummy or OtherPlayers modifiers"
    );

    // Out-of-turn return of Prayer of Weather during player 0's turn must NOT delete
    // player 0's active Turn/SelfScope TerrainCost(-2) modifier.
    assert_eq!(state.current_player_index, 0);
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    });
    assert!(
        state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Skill { skill_id, player_id }
                    if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER
                        && player_id.as_str() == TEST_PLAYER_0
            ) && m.duration == ModifierDuration::Turn
                && matches!(m.scope, ModifierScope::SelfScope)
                && matches!(m.effect, ModifierEffect::TerrainCost { amount: -2, minimum: 1, .. })
        }),
        "Out-of-turn return of Prayer of Weather must preserve owner's Turn/SelfScope TerrainCost(-2)"
    );
    assert!(
        state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Skill { skill_id, player_id }
                    if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER
                        && player_id.as_str() == TEST_PLAYER_1
            ) && m.duration == ModifierDuration::Turn
                && matches!(m.scope, ModifierScope::SelfScope)
                && matches!(m.effect, ModifierEffect::TerrainCost { amount: -1, minimum: 1, .. })
        }),
        "Returner should receive Turn/SelfScope TerrainCost(-1)"
    );

    // 2. Out-of-turn return of Nature's Vengeance in shared-assignments coop combat preserves
    //    owner's Combat/OneEnemy Attack(-1) + Cumbersome and emits zero OtherPlayers modifiers.
    let (mut combat_state, mut combat_undo) =
        setup_two_player_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_NATURES_VENGEANCE);
    let p0_id = combat_state.players[0].id.clone();
    let p1_id = combat_state.players[1].id.clone();
    let mut assignments = std::collections::BTreeMap::new();
    assignments.insert(p0_id.as_str().to_string(), vec!["enemy_0".to_string()]);
    assignments.insert(p1_id.as_str().to_string(), vec!["enemy_1".to_string()]);
    let entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            mk_types::hex::HexCoord::new(0, 0),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            mk_types::hex::HexCoord::new(0, 0),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            true,
        ),
    ];
    crate::combat::execute_enter_combat_entries(
        &mut combat_state,
        0,
        &entries,
        false,
        None,
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            enemy_assignments: Some(assignments),
            cooperative_participants: vec![p0_id, p1_id],
            active_cooperative_participant_idx: Some(0),
            ..Default::default()
        },
    )
    .unwrap();
    apply_enumerated(&mut combat_state, &mut combat_undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE)
    });
    assert!(
        !combat_state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.scope, ModifierScope::OtherPlayers)),
        "Placing Nature's Vengeance in center must emit zero OtherPlayers modifiers"
    );

    apply_enumerated_for(&mut combat_state, &mut combat_undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE)
    });
    assert!(combat_state.interactive_skill_center.is_empty());
    assert!(
        !combat_state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.scope, ModifierScope::OtherPlayers)),
        "Zero OtherPlayers modifiers after return"
    );
    assert!(
        combat_state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Skill { skill_id, player_id }
                    if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE
                        && player_id.as_str() == TEST_PLAYER_0
            ) && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
                && matches!(
                    m.effect,
                    ModifierEffect::EnemyStat {
                        stat: EnemyStat::Attack,
                        amount: -1,
                        ..
                    }
                )
        }),
        "Owner's Combat/OneEnemy Attack(-1) modifier must survive out-of-turn return"
    );
    assert!(
        combat_state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Skill { skill_id, player_id }
                    if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE
                        && player_id.as_str() == TEST_PLAYER_0
            ) && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0")
                && matches!(
                    m.effect,
                    ModifierEffect::GrantEnemyAbility {
                        ability: EnemyAbilityType::Cumbersome
                    }
                )
        }),
        "Owner's Combat/OneEnemy Cumbersome modifier must survive out-of-turn return"
    );
    assert!(
        combat_state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Skill { skill_id, player_id }
                    if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE
                        && player_id.as_str() == TEST_PLAYER_1
            ) && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_1")
                && matches!(
                    m.effect,
                    ModifierEffect::EnemyStat {
                        stat: EnemyStat::Attack,
                        amount: -1,
                        ..
                    }
                )
        }),
        "Returner should receive Combat/OneEnemy Attack(-1) on their own assigned enemy"
    );
}

#[test]
fn mana_overload_eligibility_no_owner_self_trigger_and_solo_mixed_window() {
    // 1. Multiplayer: owner cannot trigger their own Mana Overload and neither player sees it as ReturnInteractiveSkill.
    let (mut mp, mut mp_undo) = setup_two_player_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    mp.source.dice.clear();
    mp.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    mp.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    mp.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    mp.players[1].deck = vec![CardId::from(CARD_MARCH); 6];

    apply_enumerated(&mut mp, &mut mp_undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_MANA_OVERLOAD)
    });
    // Choose Green (index 2) — also grants player 0 a Green mana token.
    apply_enumerated(&mut mp, &mut mp_undo, |a| *a == LegalAction::ResolveChoice { choice_index: 2 });

    assert!(!has_return_action(&mp, &mp_undo, 0, SKILL_TOVAK_MANA_OVERLOAD));
    assert!(!has_return_action(&mp, &mp_undo, 1, SKILL_TOVAK_MANA_OVERLOAD));

    // Owner powers March with Green mana → MUST NOT self-trigger Mana Overload (+4 only, center intact).
    apply_enumerated_for(&mut mp, &mut mp_undo, 0, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(mp.players[0].move_points, 4);
    assert_eq!(mp.interactive_skill_center.len(), 1);

    // End player 0's turn → player 1 powers March with Green → triggers Mana Overload (+8 total) and clears center.
    apply_enumerated_for(&mut mp, &mut mp_undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(mp.current_player_index, 1);
    mp.players[1].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply_enumerated_for(&mut mp, &mut mp_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(mp.players[1].move_points, 8);
    assert!(mp.interactive_skill_center.is_empty());

    // 2. Solo Edge Case #3: Mana Overload placed on turn 0 + Prayer of Weather placed on turn 1.
    let (mut solo_base, mut solo_undo) = setup_with_skill(Hero::Tovak, SKILL_TOVAK_MANA_OVERLOAD);
    solo_base.source.dice.clear();
    solo_base
        .players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER));
    solo_base.players[0].hand = vec![CardId::from(CARD_MARCH); 3];
    solo_base.players[0].deck = vec![CardId::from(CARD_MARCH); 12];

    apply_enumerated(&mut solo_base, &mut solo_undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_MANA_OVERLOAD)
    });
    apply_enumerated(&mut solo_base, &mut solo_undo, |a| *a == LegalAction::ResolveChoice { choice_index: 2 });

    // Turn 0 (same turn): cannot self-trigger Mana Overload and never offered as ReturnInteractiveSkill.
    assert!(!has_return_action(&solo_base, &solo_undo, 0, SKILL_TOVAK_MANA_OVERLOAD));
    apply_enumerated(&mut solo_base, &mut solo_undo, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(solo_base.players[0].move_points, 4);
    assert_eq!(solo_base.interactive_skill_center.len(), 1);

    // End Turn 0 → Turn 1, then place Prayer of Weather on Turn 1.
    apply_enumerated(&mut solo_base, &mut solo_undo, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(solo_base.turn_number, 1);
    apply_enumerated(&mut solo_base, &mut solo_undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER)
    });
    // On Turn 1: Prayer of Weather is NOT returnable yet; Mana Overload is never manually returnable.
    assert!(!has_return_action(&solo_base, &solo_undo, 0, SKILL_NOROWAS_PRAYER_OF_WEATHER));
    assert!(!has_return_action(&solo_base, &solo_undo, 0, SKILL_TOVAK_MANA_OVERLOAD));

    // Branch A: On Turn 1, Mana Overload CAN auto-trigger for the solo player (+8 move) while Prayer stays.
    let mut branch_a = solo_base.clone();
    let mut undo_a = UndoStack::new();
    branch_a.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply_enumerated(&mut branch_a, &mut undo_a, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(branch_a.players[0].move_points, 8);
    assert_eq!(branch_a.interactive_skill_center.len(), 1);
    assert_eq!(
        branch_a.interactive_skill_center[0].skill_id.as_str(),
        SKILL_NOROWAS_PRAYER_OF_WEATHER
    );

    // Branch B: Don't trigger Mana Overload on Turn 1 → End Turn 1 → Turn 2:
    // Mana Overload expires without triggering while Prayer of Weather becomes returnable.
    let mut branch_b = solo_base;
    let mut undo_b = UndoStack::new();
    play_march_and_end_turn(&mut branch_b, &mut undo_b, 0);
    assert_eq!(branch_b.turn_number, 2);
    assert!(has_return_action(&branch_b, &undo_b, 0, SKILL_NOROWAS_PRAYER_OF_WEATHER));
    assert_eq!(branch_b.interactive_skill_center.len(), 1);
    assert_eq!(
        branch_b.interactive_skill_center[0].skill_id.as_str(),
        SKILL_NOROWAS_PRAYER_OF_WEATHER
    );
    branch_b.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply_enumerated(&mut branch_b, &mut undo_b, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(
        branch_b.players[0].move_points, 4,
        "Expired Mana Overload must not grant +4 bonus on turn 2"
    );
}

#[test]
fn source_opening_end_to_end_in_turn_and_out_of_turn_across_real_end_turn() {
    let setup_source_opening = || {
        let (mut state, undo) =
            setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
        state.players[0].hand = vec![CardId::from(CARD_MARCH); 2];
        state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
        state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SPACE_BENDING)];
        state.players[1].deck = vec![CardId::from(CARD_MARCH); 6];
        state.source.dice = vec![
            SourceDie {
                id: mk_types::ids::SourceDieId::from(DIE_0),
                color: ManaColor::Green,
                is_depleted: false,
                taken_by_player_id: None,
            },
            SourceDie {
                id: mk_types::ids::SourceDieId::from(DIE_1),
                color: ManaColor::Blue,
                is_depleted: false,
                taken_by_player_id: None,
            },
        ];
        (state, undo)
    };

    // Case 1: In-turn return after Goldyx's real EndTurn.
    let (mut state, mut undo) = setup_source_opening();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    // Skip reroll (index 0) → placed in center.
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.interactive_skill_center.len(), 1);

    // Goldyx executes real EndTurn → placement MUST survive!
    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.current_player_index, 1);
    assert_eq!(
        state.interactive_skill_center.len(),
        1,
        "Owner EndTurn must not wipe unreturned Source Opening from center"
    );
    assert!(has_return_action(&state, &undo, 1, SKILL_GOLDYX_SOURCE_OPENING));

    // Player 1 returns Source Opening → removed from center (cannot be returned twice).
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    assert!(state.interactive_skill_center.is_empty());
    assert!(!has_return_action(&state, &undo, 1, SKILL_GOLDYX_SOURCE_OPENING));
    assert_eq!(state.pending_source_opening_returns.len(), 1);

    // Player 1 uses normal Green die on March and Source Opening's extra Blue die on Space Bending (Spell).
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    assert_eq!(state.players[1].used_die_ids.len(), 2);

    // Player 1 executes real EndTurn → pauses on SourceOpeningDieChoice (Green, Blue);
    // choosing Blue grants Goldyx 1 Blue crystal and opens SourceOpeningReroll(DIE_1).
    let blue_before = state.players[0].crystals.blue;
    let green_before = state.players[0].crystals.green;
    apply_enumerated_for(&mut state, &mut undo, 1, |a| matches!(a, LegalAction::EndTurn));
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { ref options, .. })
            if options.len() == 2
    ));
    resolve_source_opening_die_choice_color(&mut state, &mut undo, 1, BasicManaColor::Blue);
    assert_eq!(state.players[0].crystals.blue, blue_before + 1);
    assert_eq!(state.players[0].crystals.green, green_before);
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));
    assert!(state.pending_source_opening_returns.is_empty());

    // Complete reroll choice → EndTurn resumes cleanly to player 0.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    assert_eq!(state.current_player_index, 0);

    // Case 2 (Edge Case #1): Out-of-turn return during Goldyx's turn, followed by Goldyx's real EndTurn.
    let (mut oot, mut oot_undo) = setup_source_opening();
    apply_enumerated(&mut oot, &mut oot_undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut oot, &mut oot_undo, |a| *a == LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(oot.current_player_index, 0);

    // Player 1 returns Source Opening out-of-turn during Goldyx's turn.
    apply_enumerated_for(&mut oot, &mut oot_undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    assert!(oot.interactive_skill_center.is_empty());
    assert!(!has_return_action(&oot, &oot_undo, 1, SKILL_GOLDYX_SOURCE_OPENING));
    assert_eq!(oot.pending_source_opening_returns.len(), 1);

    // Goldyx executes real EndTurn → must NOT clear Player 1's ReturnedSourceOpening or ExtraSourceDie.
    play_march_and_end_turn(&mut oot, &mut oot_undo, 0);
    assert_eq!(oot.current_player_index, 1);
    assert_eq!(
        oot.pending_source_opening_returns.len(),
        1,
        "Goldyx's EndTurn must not clear Player 1's out-of-turn ReturnedSourceOpening settlement"
    );

    // Player 1 spends both dice on their turn (normal Green on March, extra Blue on Space Bending)
    // and executes real EndTurn → Goldyx gains Blue crystal + reroll prompt.
    apply_enumerated_for(&mut oot, &mut oot_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut oot, &mut oot_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    let oot_blue_before = oot.players[0].crystals.blue;
    let oot_green_before = oot.players[0].crystals.green;
    apply_enumerated_for(&mut oot, &mut oot_undo, 1, |a| matches!(a, LegalAction::EndTurn));
    resolve_source_opening_die_choice_color(&mut oot, &mut oot_undo, 1, BasicManaColor::Blue);
    assert_eq!(oot.players[0].crystals.blue, oot_blue_before + 1);
    assert_eq!(oot.players[0].crystals.green, oot_green_before);
    assert!(matches!(
        oot.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));
    assert!(oot.pending_source_opening_returns.is_empty());
}

#[test]
fn the_right_moment_and_owner_turn_start_expire_only_owners_placements() {
    use mk_types::modifier::ModifierScope;

    // Setup 2-player game where BOTH player 0 and player 1 hold center placements simultaneously
    // (including Mana Overload, Mana Enhancement, Source Opening, and Nature's Vengeance)
    // plus an unsettled pending Source Opening return.
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH); 3];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    state.players[0].selected_tactic = Some(mk_types::TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    state.players[1].hand = vec![CardId::from(CARD_MARCH); 3];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 6];

    // Player 0's placements
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        InteractiveSkillPayload::PrayerOfWeather,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red,
        },
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
        InteractiveSkillPayload::ManaEnhancement {
            marked_color: BasicManaColor::Blue,
        },
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        InteractiveSkillPayload::NaturesVengeance,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        InteractiveSkillPayload::WolfsHowl,
    );

    // Player 1's placements + returned Source Opening settlement
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        1,
        &SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
        InteractiveSkillPayload::RitualOfPain,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        1,
        &SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        InteractiveSkillPayload::NaturesVengeance,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        1,
        &SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        InteractiveSkillPayload::WolfsHowl,
    );
    state
        .pending_source_opening_returns
        .push(ReturnedSourceOpening {
            owner_id: PlayerId::from(TEST_PLAYER_0),
            returning_player_id: PlayerId::from(TEST_PLAYER_1),
            used_die_count_at_return: 0,
        });

    // 1. The Right Moment via real ActivateTactic + EndTurn:
    //    increments turn_number, expires ALL of player 0's placements,
    //    and leaves player 1's placements and Source Opening settlement intact.
    let turn_before = state.turn_number;
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::ActivateTactic)
    });
    play_march_and_end_turn(&mut state, &mut undo, 0);

    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.turn_number, turn_before + 1);
    assert!(
        !state
            .interactive_skill_center
            .iter()
            .any(|p| p.owner_id.as_str() == TEST_PLAYER_0),
        "The Right Moment must expire all placements owned by player 0"
    );
    assert_eq!(
        state
            .interactive_skill_center
            .iter()
            .filter(|p| p.owner_id.as_str() == TEST_PLAYER_1)
            .count(),
        3,
        "The Right Moment must leave player 1's placements intact"
    );
    assert!(!state.active_modifiers.iter().any(|m| {
        matches!(m.scope, ModifierScope::OtherPlayers)
    }));
    assert_eq!(state.pending_source_opening_returns.len(), 1);

    // 2. Multiplayer owner turn start: player 0 re-places Prayer of Weather and ends turn →
    //    player 1's turn starts → player 1's placements expire while player 0's Prayer survives.
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        InteractiveSkillPayload::PrayerOfWeather,
    );
    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.current_player_index, 1);
    assert!(
        !state
            .interactive_skill_center
            .iter()
            .any(|p| p.owner_id.as_str() == TEST_PLAYER_1),
        "Player 1's placements must expire when player 1's turn starts"
    );
    assert!(
        state
            .interactive_skill_center
            .iter()
            .any(|p| p.owner_id.as_str() == TEST_PLAYER_0
                && p.skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER),
        "Player 0's placement must survive into player 1's turn"
    );
}

#[test]
fn round_cleanup_via_real_end_turn_clears_center_and_source_opening_returns() {
    use mk_types::modifier::ModifierScope;

    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck.clear();
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 4];

    // End of round already announced by player 0; player 1 is on the final turn of Round 1.
    state.end_of_round_announced_by = Some(PlayerId::from(TEST_PLAYER_0));
    state.players_with_final_turn = vec![PlayerId::from(TEST_PLAYER_1)];
    state.current_player_index = 1;

    // Populate center with Mana Overload, Mana Enhancement, Source Opening, Nature's Vengeance,
    // plus an unsettled ReturnedSourceOpening belonging to player 0 (never ended another turn).
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red,
        },
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
        InteractiveSkillPayload::ManaEnhancement {
            marked_color: BasicManaColor::Green,
        },
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        InteractiveSkillPayload::NaturesVengeance,
    );
    state
        .pending_source_opening_returns
        .push(ReturnedSourceOpening {
            owner_id: PlayerId::from(TEST_PLAYER_1),
            returning_player_id: PlayerId::from(TEST_PLAYER_0),
            used_die_count_at_return: 0,
        });

    assert_eq!(state.round, 1);
    play_march_and_end_turn(&mut state, &mut undo, 1);

    assert_eq!(state.round, 2, "final turn EndTurn should transition to Round 2");
    assert!(
        state.interactive_skill_center.is_empty(),
        "end_round must clear all remaining interactive_skill_center placements"
    );
    assert!(
        state.pending_source_opening_returns.is_empty(),
        "end_round must clear unsettled pending_source_opening_returns"
    );
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.scope, ModifierScope::OtherPlayers)),
        "Co-op interactive skills must have zero OtherPlayers modifiers"
    );
}

#[test]
fn gamestate_serde_round_trip_preserves_explicit_interactive_skill_center() {
    let (mut state, _undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);

    state.interactive_skill_center = vec![
        InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            owner_id: PlayerId::from(TEST_PLAYER_0),
            placement_turn: 0,
            payload: InteractiveSkillPayload::PrayerOfWeather,
        },
        InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
            owner_id: PlayerId::from(TEST_PLAYER_0),
            placement_turn: 1,
            payload: InteractiveSkillPayload::RitualOfPain,
        },
        InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
            owner_id: PlayerId::from(TEST_PLAYER_1),
            placement_turn: 2,
            payload: InteractiveSkillPayload::NaturesVengeance,
        },
        InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
            owner_id: PlayerId::from(TEST_PLAYER_0),
            placement_turn: 3,
            payload: InteractiveSkillPayload::ManaOverload {
                marked_color: ManaColor::Black,
            },
        },
        InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
            owner_id: PlayerId::from(TEST_PLAYER_1),
            placement_turn: 4,
            payload: InteractiveSkillPayload::ManaEnhancement {
                marked_color: BasicManaColor::White,
            },
        },
        InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
            owner_id: PlayerId::from(TEST_PLAYER_0),
            placement_turn: 5,
            payload: InteractiveSkillPayload::SourceOpening,
        },
        InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
            owner_id: PlayerId::from(TEST_PLAYER_1),
            placement_turn: 6,
            payload: InteractiveSkillPayload::WolfsHowl,
        },
    ];
    state.pending_source_opening_returns = vec![ReturnedSourceOpening {
        owner_id: PlayerId::from(TEST_PLAYER_0),
        returning_player_id: PlayerId::from(TEST_PLAYER_1),
        used_die_count_at_return: 1,
    }];
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER));

    let json_val = serde_json::to_value(&state).unwrap();
    assert!(json_val.get("mana_overload_center").is_none());
    assert!(json_val.get("mana_enhancement_center").is_none());
    assert!(json_val.get("source_opening_center").is_none());
    assert!(json_val["players"][0]["skill_flip_state"]
        .get("placement_turn")
        .is_none());

    let restored: GameState = serde_json::from_value(json_val).unwrap();
    assert_eq!(restored.interactive_skill_center, state.interactive_skill_center);
    assert_eq!(
        restored.pending_source_opening_returns,
        state.pending_source_opening_returns
    );
    assert_eq!(
        restored.players[0].skill_flip_state.flipped_skills,
        state.players[0].skill_flip_state.flipped_skills
    );
}

fn setup_three_player_dual_source_opening(
    p2_hand: Vec<CardId>,
    dice: Vec<(&str, ManaColor)>,
) -> (GameState, UndoStack) {
    const TEST_PLAYER_2: &str = "player_2";

    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Goldyx, Hero::Tovak],
        mk_data::scenarios::first_reconnaissance_2p(),
        mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.turn_order = vec![
        PlayerId::from(TEST_PLAYER_0),
        PlayerId::from(TEST_PLAYER_1),
        PlayerId::from(TEST_PLAYER_2),
    ];
    state.current_player_index = 2;
    state.players[2].hand = p2_hand;
    state.players[2].deck = vec![CardId::from(CARD_MARCH); 6];
    state.source.dice = dice
        .into_iter()
        .map(|(id, color)| SourceDie {
            id: mk_types::ids::SourceDieId::from(id),
            color,
            is_depleted: false,
            taken_by_player_id: None,
        })
        .collect();

    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        1,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    (state, UndoStack::new())
}

#[test]
fn multi_source_opening_returns_settle_all_entries_across_reroll_resume() {
    use mk_data::cards::CARD_WINGS_OF_WIND;

    const DIE_2: &str = "die_2";

    let (mut state, mut undo) = setup_three_player_dual_source_opening(
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SPACE_BENDING),
            CardId::from(CARD_WINGS_OF_WIND),
        ],
        vec![
            (DIE_0, ManaColor::Green),
            (DIE_1, ManaColor::Blue),
            (DIE_2, ManaColor::White),
        ],
    );

    // Player 2 spends normal Green die, returns player_0's Source Opening, spends extra Blue die,
    // returns player_1's Source Opening, and spends extra White die.
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND)
    });
    // Resolve Wings of Wind distance choice (0 hexes).
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });
    assert_eq!(state.players[2].used_die_ids.len(), 3);
    assert_eq!(state.pending_source_opening_returns.len(), 2);

    let p0_blue_before = state.players[0].crystals.blue;
    let p1_white_before = state.players[1].crystals.white;

    // EndTurn settles player_1's return first (LIFO): choose DIE_2 (White), then pause for reroll
    // before settling player_0's earlier return.
    apply_enumerated_for(&mut state, &mut undo, 2, |a| matches!(a, LegalAction::EndTurn));
    resolve_source_opening_die_choice_color(&mut state, &mut undo, 2, BasicManaColor::White);
    assert_eq!(state.players[1].crystals.white, p1_white_before + 1);
    assert_eq!(state.players[0].crystals.blue, p0_blue_before);
    assert_eq!(state.pending_source_opening_returns.len(), 1);
    assert!(matches!(
        state.players[2].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_2
    ));

    // Resolving the first reroll must resume EndTurnStage::SourceOpening and prompt for player_0's return (choose DIE_1 Blue).
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    resolve_source_opening_die_choice_color(&mut state, &mut undo, 2, BasicManaColor::Blue);
    assert_eq!(state.players[0].crystals.blue, p0_blue_before + 1);
    assert!(matches!(
        state.players[2].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));
    assert!(state.pending_source_opening_returns.is_empty());

    // Resolving the second reroll finishes Player 2's turn cleanly.
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    assert_eq!(state.current_player_index, 0);
}

#[test]
fn multi_source_opening_returns_before_spending_do_not_settle_normal_die() {
    use mk_data::cards::CARD_WINGS_OF_WIND;
    const DIE_2: &str = "die_2";

    let (mut state, mut undo) = setup_three_player_dual_source_opening(
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_SPACE_BENDING)],
        vec![(DIE_0, ManaColor::Green), (DIE_1, ManaColor::Blue)],
    );

    // Player 2 returns BOTH Source Openings BEFORE spending any dice (both record count 0).
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    assert_eq!(state.pending_source_opening_returns.len(), 2);

    // Player 2 spends ONLY 1 normal Green die (March) + 1 extra Blue die (Space Bending).
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    assert_eq!(state.players[2].used_die_ids.len(), 2);

    let p0_before = state.players[0].crystals;
    let p1_blue_before = state.players[1].crystals.blue;

    // EndTurn opens die choice for player_1's return; selecting Blue settles DIE_1.
    apply_enumerated_for(&mut state, &mut undo, 2, |a| matches!(a, LegalAction::EndTurn));
    resolve_source_opening_die_choice_color(&mut state, &mut undo, 2, BasicManaColor::Blue);
    assert_eq!(state.players[1].crystals.blue, p1_blue_before + 1);
    assert_eq!(state.players[0].crystals, p0_before);
    assert!(matches!(
        state.players[2].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));

    // Resolving the single extra die's reroll must NOT settle player_0's return against the
    // remaining normal Green die (DIE_0): no crystal for player_0, no second reroll prompt,
    // and turn advances directly to player_0.
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    assert_eq!(
        state.players[0].crystals, p0_before,
        "normal Source die must not grant a crystal to the second Source Opening owner"
    );
    assert!(
        state.players[2].pending.active.is_none(),
        "normal Source die must not open a second SourceOpeningReroll prompt"
    );
    assert!(state.pending_source_opening_returns.is_empty());
    assert_eq!(state.current_player_index, 0);

    // Companion check: returning BOTH placements before spending, then spending 1 normal die
    // + 2 extra dice MUST pay BOTH owners (White to player_1, Blue to player_0) while still
    // leaving the normal Green die untouched.
    let (mut both, mut both_undo) = setup_three_player_dual_source_opening(
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SPACE_BENDING),
            CardId::from(CARD_WINGS_OF_WIND),
        ],
        vec![
            (DIE_0, ManaColor::Green),
            (DIE_1, ManaColor::Blue),
            (DIE_2, ManaColor::White),
        ],
    );
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND)
    });
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });
    let both_p0_blue = both.players[0].crystals.blue;
    let both_p1_white = both.players[1].crystals.white;

    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| matches!(a, LegalAction::EndTurn));
    resolve_source_opening_die_choice_color(&mut both, &mut both_undo, 2, BasicManaColor::White);
    assert_eq!(both.players[1].crystals.white, both_p1_white + 1);
    assert!(matches!(
        both.players[2].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_2
    ));
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    resolve_source_opening_die_choice_color(&mut both, &mut both_undo, 2, BasicManaColor::Blue);
    assert_eq!(both.players[0].crystals.blue, both_p0_blue + 1);
    assert!(matches!(
        both.players[2].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));
    apply_enumerated_for(&mut both, &mut both_undo, 2, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    assert!(both.pending_source_opening_returns.is_empty());
    assert_eq!(both.current_player_index, 0);
}

#[test]
fn source_opening_settlement_emits_owner_crystal_and_reroll_turn_started_events() {
    use mk_types::events::GameEvent;

    // Out-of-turn Source Opening return: owner is player_0, returner is player_1.
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    state.players[1].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SPACE_BENDING),
    ];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 6];
    state.source.dice = vec![
        SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_0),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_1),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });
    // Player 1 returns out of turn during Goldyx's turn.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    play_march_and_end_turn(&mut state, &mut undo, 0);

    // Player 1 spends normal Green die (March) + extra Blue die (Space Bending), then EndTurn.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });

    let end_turn_res =
        apply_enumerated_for(&mut state, &mut undo, 1, |a| matches!(a, LegalAction::EndTurn));
    assert!(
        !end_turn_res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::CrystalGained { .. })),
        "EndTurn pausing on SourceOpeningDieChoice must not emit CrystalGained yet"
    );
    let choice_res =
        resolve_source_opening_die_choice_color(&mut state, &mut undo, 1, BasicManaColor::Blue);
    assert!(
        choice_res.events.iter().any(|e| matches!(
            e,
            GameEvent::CrystalGained { player_id, color }
                if player_id.as_str() == TEST_PLAYER_0 && *color == BasicManaColor::Blue
        )),
        "Resolving SourceOpeningDieChoice must emit CrystalGained for the skill owner"
    );

    let reroll_res = apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    assert!(
        reroll_res.events.iter().any(|e| matches!(
            e,
            GameEvent::TurnStarted { player_id, .. } if player_id.as_str() == TEST_PLAYER_0
        )),
        "ResolveSourceOpeningReroll resuming EndTurn must emit TurnStarted"
    );

    // Overflow check: if the skill owner is already at max 3 crystals for the die color,
    // settlement overflows to a mana token and MUST NOT emit CrystalGained.
    let (mut cap_state, mut cap_undo) =
        setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    cap_state.players[0].crystals.blue = 3;
    cap_state.players[1].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SPACE_BENDING),
    ];
    cap_state.players[1].deck = vec![CardId::from(CARD_MARCH); 6];
    cap_state.source.dice = vec![
        SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_0),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_1),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    crate::skills::skills_interactive::place_skill_in_center(
        &mut cap_state,
        0,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    cap_state.current_player_index = 1;
    apply_enumerated_for(&mut cap_state, &mut cap_undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut cap_state, &mut cap_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut cap_state, &mut cap_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated_for(&mut cap_state, &mut cap_undo, 1, |a| matches!(a, LegalAction::EndTurn));
    let cap_res = resolve_source_opening_die_choice_color(
        &mut cap_state,
        &mut cap_undo,
        1,
        BasicManaColor::Blue,
    );
    assert!(
        !cap_res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::CrystalGained { .. })),
        "mana-token overflow at max 3 crystals must not emit CrystalGained"
    );
    assert_eq!(cap_state.players[0].crystals.blue, 3);
    assert_eq!(cap_state.players[0].pure_mana.len(), 1);
    assert_eq!(cap_state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert!(matches!(
        cap_state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));

    // Solo self-settlement check: owner == returner emits exactly one CrystalGained (no duplicate).
    let (mut solo, mut solo_undo) = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    solo.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SPACE_BENDING),
    ];
    solo.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    solo.source.dice = vec![
        SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_0),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_1),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    crate::skills::skills_interactive::place_skill_in_center(
        &mut solo,
        0,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    solo.turn_number = 1;
    apply_enumerated(&mut solo, &mut solo_undo, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut solo, &mut solo_undo, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated(&mut solo, &mut solo_undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated(&mut solo, &mut solo_undo, |a| matches!(a, LegalAction::EndTurn));
    let solo_res =
        resolve_source_opening_die_choice_color(&mut solo, &mut solo_undo, 0, BasicManaColor::Blue);
    let crystal_events: Vec<_> = solo_res
        .events
        .iter()
        .filter(|e| matches!(
            e,
            GameEvent::CrystalGained { player_id, color }
                if player_id.as_str() == TEST_PLAYER_0 && *color == BasicManaColor::Blue
        ))
        .collect();
    assert_eq!(
        crystal_events.len(),
        1,
        "solo self-settlement must emit exactly one CrystalGained event"
    );
}

#[test]
fn round_end_expires_unsettled_source_opening_extra_die_and_terminal_round_clears_center() {
    use mk_types::modifier::{ModifierScope, RuleOverride};

    // Part 1: Normal round end expires a returned Source Opening's Turn-duration ExtraSourceDie
    // modifier so it cannot leak into the next round when the returner didn't take a turn.
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 4];
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 4];

    // Goldyx (player 0) places Source Opening, player 1 returns it during player 0's turn,
    // and player 0 announces end of round while player 1's round-order token is flipped
    // (skipping player 1's final turn so player 1's EndTurn never runs).
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        0,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    assert!(
        crate::modifiers::is_rule_active(&state, 1, RuleOverride::ExtraSourceDie),
        "returning Source Opening should grant ExtraSourceDie to player 1"
    );
    assert_eq!(state.pending_source_opening_returns.len(), 1);

    // End of round already announced by player 1; player 0 is on the final turn of Round 1.
    state.end_of_round_announced_by = Some(PlayerId::from(TEST_PLAYER_1));
    state.players_with_final_turn = vec![PlayerId::from(TEST_PLAYER_0)];
    state.current_player_index = 0;

    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.round, 2);
    assert!(state.pending_source_opening_returns.is_empty());
    assert!(
        !crate::modifiers::is_rule_active(&state, 1, RuleOverride::ExtraSourceDie),
        "round end must expire unsettled Source Opening ExtraSourceDie modifier before Round 2"
    );

    // Part 2: Terminal final-round end_round clears unreturned center placements, their
    // OtherPlayers modifiers, and unsettled Source Opening returns while finalizing game end.
    let (mut term, mut term_undo) =
        setup_two_player_with_skill(Hero::Norowas, SKILL_NOROWAS_PRAYER_OF_WEATHER);
    term.source.dice.clear();
    term.round = term.scenario_config.total_rounds;
    term.players[0].hand = vec![CardId::from(CARD_MARCH)];
    term.players[0].deck.clear();
    term.players[1].hand = vec![CardId::from(CARD_MARCH)];
    term.players[1].deck = vec![CardId::from(CARD_MARCH); 4];
    term.end_of_round_announced_by = Some(PlayerId::from(TEST_PLAYER_0));
    term.players_with_final_turn = vec![PlayerId::from(TEST_PLAYER_1)];
    term.current_player_index = 1;

    crate::skills::skills_interactive::place_skill_in_center(
        &mut term,
        0,
        &SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        InteractiveSkillPayload::PrayerOfWeather,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut term,
        0,
        &SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        InteractiveSkillPayload::NaturesVengeance,
    );
    term.pending_source_opening_returns
        .push(ReturnedSourceOpening {
            owner_id: PlayerId::from(TEST_PLAYER_1),
            returning_player_id: PlayerId::from(TEST_PLAYER_0),
            used_die_count_at_return: 0,
        });

    play_march_and_end_turn(&mut term, &mut term_undo, 1);
    assert!(term.game_ended);
    assert!(
        term.interactive_skill_center.is_empty(),
        "terminal end_round must clear unreturned interactive_skill_center placements"
    );
    assert!(
        term.pending_source_opening_returns.is_empty(),
        "terminal end_round must clear unsettled pending_source_opening_returns"
    );
    assert!(
        !term
            .active_modifiers
            .iter()
            .any(|m| matches!(m.scope, ModifierScope::OtherPlayers)),
        "Co-op interactive skills must have zero OtherPlayers modifiers"
    );
}

fn setup_source_opening_with_dice(
    dice: Vec<(&str, ManaColor, bool)>,
) -> (GameState, UndoStack) {
    let (mut state, undo) =
        setup_two_player_with_skill(Hero::Goldyx, SKILL_GOLDYX_SOURCE_OPENING);
    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = vec![CardId::from(CARD_MARCH); 2];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    state.players[1].hand = vec![CardId::from(CARD_MARCH); 2];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 6];
    state.source.dice = dice
        .into_iter()
        .map(|(id, color, is_depleted)| SourceDie {
            id: mk_types::ids::SourceDieId::from(id),
            color,
            is_depleted,
            taken_by_player_id: None,
        })
        .collect();
    (state, undo)
}

fn activate_and_return_source_opening(
    state: &mut GameState,
    undo: &mut UndoStack,
    returner_idx: usize,
) {
    apply_enumerated(state, undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(state, undo, |a| *a == LegalAction::ResolveChoice { choice_index: 0 });
    if state.current_player_index as usize != returner_idx {
        state.current_player_index = returner_idx as u32;
    }
    apply_enumerated_for(state, undo, returner_idx, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
}

#[test]
fn source_opening_day_all_black_depleted_dice_reroll() {
    let (mut state, mut undo) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Black, true),
        (DIE_1, ManaColor::Black, true),
    ]);
    // Ensure deterministic roll to a basic color so we observe is_depleted clearing.
    state.rng = mk_types::rng::RngState::new(100);
    let rng_before = state.rng.counter;

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });

    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(choice)) => {
            assert!(
                matches!(
                    choice.resolution,
                    mk_types::pending::ChoiceResolution::SourceOpeningDieSelect { ref die_ids }
                        if die_ids.len() == 2
                ),
                "All depleted Black dice in Source must be offered for reroll"
            );
            assert_eq!(choice.options.len(), 3);
        }
        other => panic!("Expected SourceOpeningDieSelect, got {other:?}"),
    }

    // Reroll first Black die (index 1).
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::ResolveChoice { choice_index: 1 });
    assert!(state.rng.counter > rng_before);
    assert!(state
        .interactive_skill_center
        .iter()
        .any(|p| p.payload == InteractiveSkillPayload::SourceOpening));
    let rerolled = &state.source.dice[0];
    assert_eq!(
        rerolled.is_depleted,
        crate::mana::is_depleted_for_time(rerolled.color, TimeOfDay::Day)
    );
    assert!(rerolled.taken_by_player_id.is_none());
}

#[test]
fn source_opening_extra_basic_die_powers_two_actions_and_spell_then_action() {
    // 1. Two Action cards using two basic Source dice.
    let (mut two_actions, mut undo_a) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Blue, false),
    ]);
    two_actions.players[1].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(mk_data::cards::CARD_STAMINA),
    ];
    activate_and_return_source_opening(&mut two_actions, &mut undo_a, 1);

    apply_enumerated_for(&mut two_actions, &mut undo_a, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut two_actions, &mut undo_a, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == mk_data::cards::CARD_STAMINA)
    });
    assert_eq!(two_actions.players[1].used_die_ids.len(), 2);
    assert_eq!(two_actions.players[1].move_points, 8);

    // 2. Spell first, then Action card second (no normal-slot starvation bug).
    let (mut spell_then_action, mut undo_b) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Blue, false),
        (DIE_1, ManaColor::Green, false),
    ]);
    spell_then_action.players[1].hand =
        vec![CardId::from(CARD_SPACE_BENDING), CardId::from(CARD_MARCH)];
    activate_and_return_source_opening(&mut spell_then_action, &mut undo_b, 1);

    apply_enumerated_for(&mut spell_then_action, &mut undo_b, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated_for(&mut spell_then_action, &mut undo_b, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(spell_then_action.players[1].used_die_ids.len(), 2);
    assert_eq!(spell_then_action.players[1].move_points, 4);
}

fn play_powered_with_die(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    card_id: &str,
    mana_color: Option<BasicManaColor>,
    expected_die_id: &str,
) {
    apply_enumerated_for(state, undo, player_idx, |a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id: cid, mana_color: mc, .. }
                if cid.as_str() == card_id && (mana_color.is_none() || *mc == mana_color)
        )
    });
    if let Some(mk_types::pending::ActivePending::Choice(choice)) =
        &state.players[player_idx].pending.active
    {
        if let mk_types::pending::ChoiceResolution::ManaSourceSelect { payments, .. } =
            &choice.resolution
        {
            let idx = payments
                .iter()
                .position(|p| match p.colored_source() {
                    mk_types::pending::CardManaSource::Spend(info) => {
                        info.die_id.as_deref() == Some(expected_die_id)
                    }
                    _ => false,
                })
                .unwrap_or_else(|| {
                    panic!("Expected die {expected_die_id} in ManaSourceSelect options {payments:?}")
                });
            apply_enumerated_for(state, undo, player_idx, |a| {
                *a == LegalAction::ResolveChoice { choice_index: idx }
            });
        }
    }
}

#[test]
fn source_opening_basic_only_order_independent_and_blocks_two_gold_or_gold_black() {
    use mk_data::cards::{CARD_FIREBALL, CARD_STAMINA};
    use mk_types::ids::{EnemyId, ModifierId};
    use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride};
    use mk_types::state::{CombatEnemy, CombatState};

    const DIE_2: &str = "die_2";
    const MOD_ALLOW_GOLD_NIGHT: &str = "allow_gold_at_night";
    const ENEMY_INST_0: &str = "enemy_0";

    // Case 1: basic (Green) first, then Gold -> allowed.
    let (mut basic_then_gold, mut undo_1) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Gold, false),
    ]);
    basic_then_gold.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
    activate_and_return_source_opening(&mut basic_then_gold, &mut undo_1, 1);
    play_powered_with_die(&mut basic_then_gold, &mut undo_1, 1, CARD_MARCH, None, DIE_0);
    play_powered_with_die(&mut basic_then_gold, &mut undo_1, 1, CARD_STAMINA, None, DIE_1);
    assert_eq!(basic_then_gold.players[1].used_die_ids.len(), 2);

    // Case 2: Gold first, then basic (Green) -> allowed.
    let (mut gold_then_basic, mut undo_2) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Gold, false),
        (DIE_1, ManaColor::Green, false),
    ]);
    gold_then_basic.players[1].hand = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_MARCH)];
    activate_and_return_source_opening(&mut gold_then_basic, &mut undo_2, 1);
    play_powered_with_die(&mut gold_then_basic, &mut undo_2, 1, CARD_STAMINA, None, DIE_0);
    play_powered_with_die(&mut gold_then_basic, &mut undo_2, 1, CARD_MARCH, None, DIE_1);
    assert_eq!(gold_then_basic.players[1].used_die_ids.len(), 2);

    // Case 3: Gold first, then 2nd Gold -> blocked!
    let (mut gold_then_gold, mut undo_3) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Gold, false),
        (DIE_1, ManaColor::Gold, false),
    ]);
    gold_then_gold.players[1].hand = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_MARCH)];
    activate_and_return_source_opening(&mut gold_then_gold, &mut undo_3, 1);
    play_powered_with_die(&mut gold_then_gold, &mut undo_3, 1, CARD_STAMINA, None, DIE_0);
    let legal_after_gold = enumerate_legal_actions_with_undo(&gold_then_gold, 1, &undo_3);
    assert!(
        !legal_after_gold
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)),
        "2nd Gold die must not be allowed via Source Opening basic-only slot"
    );

    // Case 4: Strong Spell with Gold + Black -> blocked (2 non-basic dice need 2 normal slots),
    // while Red + Black -> allowed.
    let (mut strong_gold_black, mut undo_4) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Gold, false),
        (DIE_1, ManaColor::Black, false),
    ]);
    strong_gold_black.time_of_day = TimeOfDay::Night;
    strong_gold_black.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    strong_gold_black.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_ALLOW_GOLD_NIGHT),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: strong_gold_black.players[1].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::AllowGoldAtNight,
        },
        created_at_round: 1,
        created_by_player_id: strong_gold_black.players[1].id.clone(),
    });
    activate_and_return_source_opening(&mut strong_gold_black, &mut undo_4, 1);
    strong_gold_black.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(ENEMY_INST_0),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: Default::default(),
        }],
        ..CombatState::default()
    }));
    let legal_strong_gb = enumerate_legal_actions_with_undo(&strong_gold_black, 1, &undo_4);
    assert!(
        !legal_strong_gb
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FIREBALL)),
        "Strong spell paid with Gold + Black must not fit in 1 normal + 1 basic-only Source Opening slot"
    );

    // Add a basic Red die -> now Red + Black fits!
    strong_gold_black.source.dice.push(SourceDie {
        id: mk_types::ids::SourceDieId::from(DIE_2),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let legal_strong_rb = enumerate_legal_actions_with_undo(&strong_gold_black, 1, &undo_4);
    assert!(
        legal_strong_rb
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FIREBALL)),
        "Strong spell paid with Red + Black must be allowed via 1 normal + 1 Source Opening slot"
    );
}

#[test]
fn source_opening_strong_spell_red_plus_black_grants_red_crystal_and_reroll() {
    use mk_data::cards::CARD_FIREBALL;
    use mk_types::ids::EnemyId;
    use mk_types::state::{CombatEnemy, CombatState};

    let (mut state, mut undo) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Red, false),
        (DIE_1, ManaColor::Black, false),
    ]);
    const ENEMY_INST_0: &str = "enemy_0";
    state.time_of_day = TimeOfDay::Night;
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    activate_and_return_source_opening(&mut state, &mut undo, 1);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(ENEMY_INST_0),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: Default::default(),
        }],
        ..CombatState::default()
    }));

    // Cast Fireball powered (Red + Black) — used_die_ids ends with Black.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FIREBALL)
    });
    assert_eq!(state.players[1].used_die_ids.len(), 2);
    assert_eq!(state.players[1].used_die_ids[1].as_str(), DIE_1);

    // Exit combat before ending turn (Attack phase EndCombatPhase closes combat).
    for phase in [CombatPhase::Block, CombatPhase::AssignDamage, CombatPhase::Attack] {
        state.combat.as_mut().unwrap().phase = phase;
        apply_enumerated_for(&mut state, &mut undo, 1, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
    }

    let red_before = state.players[0].crystals.red;
    apply_enumerated_for(&mut state, &mut undo, 1, |a| matches!(a, LegalAction::EndTurn));

    assert_eq!(
        state.players[0].crystals.red,
        red_before + 1,
        "Strong spell (Red + Black) must still grant Goldyx a Red crystal"
    );
    assert!(
        matches!(
            state.players[1].pending.active,
            Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
                if die_id.as_str() == DIE_0
        ),
        "SourceOpeningReroll must prompt for the basic Red die, not Black"
    );
}

#[test]
fn source_opening_forfeit_and_skipped_turn_clean_up_pending_returns() {
    // 1. Forfeit turn removes forfeiting player's pending_source_opening_returns while preserving others'.
    let (mut state, mut undo) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Blue, false),
    ]);
    // Player 1 returns Source Opening out-of-turn during Player 0's turn, then Player 0 announces
    // end of round and ends turn -> Player 1 has empty hand & deck and must forfeit.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::ResolveChoice { choice_index: 0 });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    state.players[1].hand.clear();
    state.players[1].deck.clear();
    state.end_of_round_announced_by = Some(PlayerId::from(TEST_PLAYER_0));
    state.players_with_final_turn = vec![PlayerId::from(TEST_PLAYER_1), PlayerId::from(TEST_PLAYER_0)];
    state.current_player_index = 1;

    // Add an unrelated player's entry to verify retain() is scoped to the forfeiting player.
    state.pending_source_opening_returns.push(ReturnedSourceOpening {
        owner_id: PlayerId::from(TEST_PLAYER_1),
        returning_player_id: PlayerId::from(TEST_PLAYER_0),
        used_die_count_at_return: 0,
    });
    assert_eq!(state.pending_source_opening_returns.len(), 2);

    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ForfeitTurn)
    });
    assert_eq!(state.pending_source_opening_returns.len(), 1);
    assert_eq!(
        state.pending_source_opening_returns[0].returning_player_id.as_str(),
        TEST_PLAYER_0
    );

    // 2. Flipped-token skipped turn removes skipped player's pending_source_opening_returns.
    let mut skip_state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Tovak, Hero::Arythea],
        mk_data::scenarios::first_reconnaissance_2p(),
        mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    let mut skip_undo = UndoStack::new();
    skip_state.round_phase = RoundPhase::PlayerTurns;
    skip_state.phase = GamePhase::Round;
    skip_state.time_of_day = TimeOfDay::Day;
    skip_state.turn_order = skip_state.players.iter().map(|p| p.id.clone()).collect();
    skip_state.current_player_index = 0;
    skip_state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    skip_state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    skip_state.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    skip_state.source.dice = vec![SourceDie {
        id: mk_types::ids::SourceDieId::from(DIE_0),
        color: ManaColor::Green,
        is_depleted: false,
        taken_by_player_id: None,
    }];

    apply_enumerated(&mut skip_state, &mut skip_undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut skip_state, &mut skip_undo, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });
    // Player 1 returns Source Opening out-of-turn during Player 0's turn, then gets skipped.
    apply_enumerated_for(&mut skip_state, &mut skip_undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    skip_state.pending_source_opening_returns.push(ReturnedSourceOpening {
        owner_id: skip_state.players[0].id.clone(),
        returning_player_id: skip_state.players[2].id.clone(),
        used_die_count_at_return: 0,
    });
    skip_state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    play_march_and_end_turn(&mut skip_state, &mut skip_undo, 0);
    assert_eq!(skip_state.current_player_index, 2);
    assert_eq!(skip_state.pending_source_opening_returns.len(), 1);
    assert_eq!(
        skip_state.pending_source_opening_returns[0].returning_player_id,
        skip_state.players[2].id
    );
}

#[test]
fn source_opening_extra_basic_die_unlocks_non_spell_mana_uses() {
    use mk_data::cards::{CARD_CRYSTALLIZE, CARD_FIREBALL, CARD_MANA_BOLT, CARD_PURE_MAGIC, CARD_SONG_OF_WIND};
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::skills::{SKILL_ARYTHEA_POLARIZATION, SKILL_GOLDYX_UNIVERSAL_POWER};
    use mk_data::units::UNIT_FIRE_MAGES;
    use mk_types::hex::HexCoord;
    use mk_types::ids::{EnemyId, RuinsTokenId, UnitId, UnitInstanceId};
    use mk_types::state::{CombatEnemy, CombatState, PlayerUnit, RuinsToken, Site};

    const UNIT_INST_FM: &str = "unit_fm";
    const ENEMY_INST_0: &str = "enemy_0";
    const ALTAR_BLUE: &str = "altar_blue";

    // Helper: player 1 has Source Opening returned and spends Gold die (normal slot) first,
    // leaving only the basic-only Source Opening slot for each non-spell use.
    let setup_after_gold = |dice: Vec<(&str, ManaColor)>| {
        let (mut state, mut undo) = setup_source_opening_with_dice(
            dice.into_iter().map(|(id, c)| (id, c, false)).collect(),
        );
        state.players[1].pure_mana.clear();
        state.players[1].crystals = Crystals::default();
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        activate_and_return_source_opening(&mut state, &mut undo, 1);
        play_powered_with_die(&mut state, &mut undo, 1, CARD_MARCH, None, DIE_0);
        assert_eq!(state.players[1].used_die_ids.len(), 1);
        (state, undo)
    };

    // 1. Unit ability (Fire Mages powered Red ability).
    let (mut unit_state, mut unit_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Red)]);
    unit_state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INST_FM),
        unit_id: UnitId::from(UNIT_FIRE_MAGES),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    unit_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![CombatEnemy {
            instance_id: mk_types::ids::CombatInstanceId::from(ENEMY_INST_0),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: Default::default(),
        }],
        ..CombatState::default()
    }));
    apply_enumerated_for(&mut unit_state, &mut unit_undo, 1, |a| {
        matches!(a, LegalAction::ActivateUnit { ability_index: 1, .. })
    });
    assert_eq!(unit_state.players[1].used_die_ids.len(), 2);

    // 2. BuySpell at Mage Tower.
    let (mut buy_state, mut buy_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Red)]);
    let pos = buy_state.players[1].position.unwrap();
    buy_state.players[0].position = Some(HexCoord::new(1, 0));
    if let Some(hex) = buy_state.map.hexes.get_mut(&pos.key()) {
        hex.site = Some(Site {
            site_type: SiteType::MageTower,
            owner: Some(buy_state.players[1].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    buy_state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    buy_state.players[1].influence_points = 7;
    apply_enumerated_for(&mut buy_state, &mut buy_undo, 1, |a| {
        matches!(a, LegalAction::BeginInteraction)
    });
    apply_enumerated_for(&mut buy_state, &mut buy_undo, 1, |a| {
        matches!(a, LegalAction::BuySpell { .. })
    });
    assert_eq!(buy_state.players[1].used_die_ids.len(), 2);

    // 3. Altar tribute (altar_blue using Gold die + Blue die -> 2 Blue tokens + 1 Blue die or 1 Blue crystal + Blue token + Blue die).
    let (mut altar_state, mut altar_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Blue)]);
    let altar_pos = altar_state.players[1].position.unwrap();
    altar_state.players[0].position = Some(HexCoord::new(1, 0));
    if let Some(hex) = altar_state.map.hexes.get_mut(&altar_pos.key()) {
        hex.site = Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.ruins_token = Some(RuinsToken {
            token_id: RuinsTokenId::from(ALTAR_BLUE),
            is_revealed: true,
        });
    }
    altar_state.players[1].pure_mana.extend([
        ManaToken { color: ManaColor::Blue, source: ManaTokenSource::Effect, cannot_power_spells: false },
        ManaToken { color: ManaColor::Blue, source: ManaTokenSource::Effect, cannot_power_spells: false },
    ]);
    apply_enumerated_for(&mut altar_state, &mut altar_undo, 1, |a| {
        matches!(a, LegalAction::AltarTribute { .. })
    });
    assert_eq!(altar_state.players[1].used_die_ids.len(), 2);

    // 4. Lake movement (Song of Wind powered via White token + Blue Source Opening die).
    let (mut lake_state, mut lake_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Blue)]);
    lake_state.players[1].hand = vec![CardId::from(CARD_SONG_OF_WIND)];
    lake_state.players[1].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    lake_state.players[1].move_points = 0;
    let player_pos = lake_state.players[1].position.unwrap();
    let lake_pos = HexCoord::new(player_pos.q + 1, player_pos.r);
    if let Some(hex) = lake_state.map.hexes.get_mut(&lake_pos.key()) {
        hex.terrain = Terrain::Lake;
        hex.enemies.clear();
        hex.rampaging_enemies.clear();
    }
    apply_enumerated_for(&mut lake_state, &mut lake_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SONG_OF_WIND)
    });
    apply_enumerated_for(&mut lake_state, &mut lake_undo, 1, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 1 } // Pay 1 Blue mana
    });
    apply_enumerated_for(&mut lake_state, &mut lake_undo, 1, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == lake_pos)
    });
    assert_eq!(lake_state.players[1].position, Some(lake_pos));
    assert_eq!(lake_state.players[1].used_die_ids.len(), 2);

    // 5. Pure Magic (basic effect spends White die after Gold die).
    let (mut pm_state, mut pm_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::White)]);
    pm_state.players[1].hand = vec![CardId::from(CARD_PURE_MAGIC)];
    apply_enumerated_for(&mut pm_state, &mut pm_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PURE_MAGIC)
    });
    assert_eq!(pm_state.players[1].used_die_ids.len(), 2);
    assert_eq!(pm_state.players[1].influence_points, 4);

    // 6. Mana Bolt (cast with Blue token + Blue die for bolt effect).
    let (mut mb_state, mut mb_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Blue)]);
    mb_state.players[1].hand = vec![CardId::from(CARD_MANA_BOLT)];
    mb_state.players[1].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    mb_state.combat = unit_state.combat.clone();
    apply_enumerated_for(&mut mb_state, &mut mb_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_BOLT)
    });
    apply_enumerated_for(&mut mb_state, &mut mb_undo, 1, |a| *a == LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(mb_state.players[1].used_die_ids.len(), 2);

    // 7. Crystallize (basic effect crystallizes Blue die).
    let (mut crys_state, mut crys_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Blue)]);
    crys_state.players[1].hand = vec![CardId::from(CARD_CRYSTALLIZE)];
    apply_enumerated_for(&mut crys_state, &mut crys_undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CRYSTALLIZE)
    });
    assert_eq!(crys_state.players[1].used_die_ids.len(), 2);
    assert_eq!(crys_state.players[1].crystals.blue, 1);

    // 8. Universal Power (spends Blue die).
    let (mut up_state, mut up_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Blue)]);
    up_state.players[1].skills.push(SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER));
    apply_enumerated_for(&mut up_state, &mut up_undo, 1, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_UNIVERSAL_POWER)
    });
    assert_eq!(up_state.players[1].used_die_ids.len(), 2);

    // 9. Polarization (converts Blue die to Red token).
    let (mut pol_state, mut pol_undo) = setup_after_gold(vec![(DIE_0, ManaColor::Gold), (DIE_1, ManaColor::Blue)]);
    pol_state.players[1].skills.push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    apply_enumerated_for(&mut pol_state, &mut pol_undo, 1, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION)
    });
    assert_eq!(pol_state.players[1].used_die_ids.len(), 2);
    assert!(pol_state.players[1].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

#[test]
fn source_opening_two_distinct_basic_dice_prompts_returner_to_choose_settlement_die() {
    let (mut state, mut undo) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Blue, false),
    ]);
    state.players[1].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SPACE_BENDING),
    ];
    activate_and_return_source_opening(&mut state, &mut undo, 1);

    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    assert_eq!(state.players[1].used_die_ids.len(), 2);

    let green_before = state.players[0].crystals.green;
    let blue_before = state.players[0].crystals.blue;

    // EndTurn must pause to let Player 1 choose between Green (DIE_0) and Blue (DIE_1)
    // before granting a crystal or opening SourceOpeningReroll.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(
        state.players[0].crystals.green, green_before,
        "must not auto-grant Green crystal before returner chooses"
    );
    assert_eq!(
        state.players[0].crystals.blue, blue_before,
        "must not auto-grant Blue crystal before returner chooses"
    );
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert_eq!(
        legal.actions,
        vec![
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
        "expected 2 ResolveChoice options for Green and Blue Source dice"
    );

    // Choose index 0 (Green, DIE_0): Goldyx gets Green crystal and Player 1 gets reroll for DIE_0.
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });
    assert_eq!(state.players[0].crystals.green, green_before + 1);
    assert_eq!(state.players[0].crystals.blue, blue_before);
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_0
    ));
}

fn resolve_source_opening_die_choice_color(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    expected_color: BasicManaColor,
) -> crate::action_pipeline::ApplyResult {
    let idx = match &state.players[player_idx].pending.active {
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { options, .. }) => options
            .iter()
            .position(|opt| opt.color == expected_color)
            .unwrap_or_else(|| {
                panic!("Expected {expected_color:?} in SourceOpeningDieChoice options {options:?}")
            }),
        other => panic!("Expected SourceOpeningDieChoice pending, got {other:?}"),
    };
    apply_enumerated_for(state, undo, player_idx, |a| {
        *a == LegalAction::ResolveChoice { choice_index: idx }
    })
}

#[test]
fn source_opening_identical_color_dice_auto_settle_and_duplicates_deduplicate() {
    use mk_data::cards::{CARD_MANA_DRAW, CARD_STAMINA};
    const DIE_2: &str = "die_2";

    // Case 1: Two identical-color basic dice (Green + Green) auto-settle with NO die-choice prompt.
    let (mut same, mut undo_same) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Green, false),
    ]);
    same.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    activate_and_return_source_opening(&mut same, &mut undo_same, 1);
    play_powered_with_die(&mut same, &mut undo_same, 1, CARD_MARCH, None, DIE_0);
    play_powered_with_die(&mut same, &mut undo_same, 1, CARD_MARCH, None, DIE_1);
    assert_eq!(same.players[1].used_die_ids.len(), 2);

    let green_before = same.players[0].crystals.green;
    apply_enumerated_for(&mut same, &mut undo_same, 1, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(same.players[0].crystals.green, green_before + 1);
    assert!(
        matches!(
            same.players[1].pending.active,
            Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
                if die_id.as_str() == DIE_0
        ),
        "2 identical-color basic dice must auto-settle directly to SourceOpeningReroll"
    );

    // Case 2: Green + Green + Blue (with Mana Draw basic) deduplicates to exactly 2 options: Green, Blue.
    let (mut dedup, mut undo_dedup) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Green, false),
        (DIE_2, ManaColor::Blue, false),
    ]);
    dedup.players[1].hand = vec![
        CardId::from(CARD_MANA_DRAW),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
    ];
    activate_and_return_source_opening(&mut dedup, &mut undo_dedup, 1);
    apply_enumerated_for(&mut dedup, &mut undo_dedup, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW)
    });
    play_powered_with_die(&mut dedup, &mut undo_dedup, 1, CARD_MARCH, None, DIE_0);
    play_powered_with_die(&mut dedup, &mut undo_dedup, 1, CARD_MARCH, None, DIE_1);
    play_powered_with_die(&mut dedup, &mut undo_dedup, 1, CARD_STAMINA, None, DIE_2);
    assert_eq!(dedup.players[1].used_die_ids.len(), 3);

    apply_enumerated_for(&mut dedup, &mut undo_dedup, 1, |a| matches!(a, LegalAction::EndTurn));
    match &dedup.players[1].pending.active {
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { options, .. }) => {
            let colors: Vec<_> = options.iter().map(|o| o.color).collect();
            assert_eq!(
                colors,
                vec![BasicManaColor::Green, BasicManaColor::Blue],
                "duplicate Green dice must collapse to 2 unique basic-color options"
            );
        }
        other => panic!("Expected SourceOpeningDieChoice, got {other:?}"),
    }
}

#[test]
fn source_opening_mana_draw_basic_vs_powered_and_mana_steal_rules() {
    use mk_data::cards::{CARD_MANA_DRAW, CARD_STAMINA, CARD_WINGS_OF_WIND};
    use mk_types::state::StoredManaDie;
    const DIE_2: &str = "die_2";
    const DIE_3: &str = "die_3";

    // Case 1: Mana Draw basic + mid-turn Source Opening return after spending Blue first:
    // spending 3 distinct basic dice (Blue, Green, White) offers all 3 colors regardless of order.
    let (mut state, mut undo) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Blue, false),
        (DIE_1, ManaColor::Green, false),
        (DIE_2, ManaColor::White, false),
    ]);
    state.players[1].hand = vec![
        CardId::from(CARD_MANA_DRAW),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WINGS_OF_WIND),
    ];
    // Goldyx places Source Opening in center and ends turn.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });
    play_march_and_end_turn(&mut state, &mut undo, 0);

    // Player 1 plays Mana Draw basic, spends Blue (DIE_0) BEFORE returning Source Opening,
    // then returns Source Opening, then spends Green (DIE_1) and White (DIE_2).
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_STAMINA)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });
    assert_eq!(state.players[1].used_die_ids.len(), 3);

    let blue_before = state.players[0].crystals.blue;
    apply_enumerated_for(&mut state, &mut undo, 1, |a| matches!(a, LegalAction::EndTurn));
    match &state.players[1].pending.active {
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { options, .. }) => {
            let colors: Vec<_> = options.iter().map(|o| o.color).collect();
            assert_eq!(
                colors,
                vec![
                    BasicManaColor::Blue,
                    BasicManaColor::Green,
                    BasicManaColor::White,
                ],
                "all 3 spent basic dice (including die spent before returning) must be selectable"
            );
        }
        other => panic!("Expected SourceOpeningDieChoice with 3 colors, got {other:?}"),
    }
    // Choose Blue (the die spent BEFORE returning Source Opening).
    resolve_source_opening_die_choice_color(&mut state, &mut undo, 1, BasicManaColor::Blue);
    assert_eq!(state.players[0].crystals.blue, blue_before + 1);
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_0
    ));

    // Case 2: Mana Draw basic + Source Opening where only 2 dice are spent (normal + Mana Draw):
    // extra_dice_used == 0 -> Source Opening is NOT settled.
    let (mut two_only, mut undo_two) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Blue, false),
        (DIE_1, ManaColor::Green, false),
    ]);
    two_only.players[1].hand = vec![
        CardId::from(CARD_MANA_DRAW),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_MARCH),
    ];
    activate_and_return_source_opening(&mut two_only, &mut undo_two, 1);
    apply_enumerated_for(&mut two_only, &mut undo_two, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW)
    });
    apply_enumerated_for(&mut two_only, &mut undo_two, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_STAMINA)
    });
    apply_enumerated_for(&mut two_only, &mut undo_two, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    let crystals_before = two_only.players[0].crystals;
    apply_enumerated_for(&mut two_only, &mut undo_two, 1, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(two_only.players[0].crystals, crystals_before);
    assert!(two_only.players[1].pending.active.is_none());
    assert_eq!(two_only.current_player_index, 0);

    // Case 3: Mana Draw powered (`mana_draw_die_ids`) and Mana Steal (`stored_mana_die`)
    // are never offered as Source Opening options.
    let (mut excl, mut undo_excl) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Blue, false),
        (DIE_2, ManaColor::Red, false),
        (DIE_3, ManaColor::White, false),
    ]);
    excl.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SPACE_BENDING)];
    activate_and_return_source_opening(&mut excl, &mut undo_excl, 1);
    // Attach DIE_2 as a Mana Draw powered die and DIE_3 as a stored Mana Steal die.
    excl.source.dice[2].taken_by_player_id = Some(excl.players[1].id.clone());
    excl.players[1].mana_draw_die_ids.push(mk_types::ids::SourceDieId::from(DIE_2));
    excl.source.dice[3].taken_by_player_id = Some(excl.players[1].id.clone());
    excl.players[1].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: mk_types::ids::SourceDieId::from(DIE_3),
        color: ManaColor::White,
    });
    excl.players[1].tactic_state.mana_steal_used_this_turn = true;

    apply_enumerated_for(&mut excl, &mut undo_excl, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut excl, &mut undo_excl, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated_for(&mut excl, &mut undo_excl, 1, |a| matches!(a, LegalAction::EndTurn));
    match &excl.players[1].pending.active {
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { options, .. }) => {
            let colors: Vec<_> = options.iter().map(|o| o.color).collect();
            assert_eq!(
                colors,
                vec![BasicManaColor::Green, BasicManaColor::Blue],
                "Mana Draw powered (Red) and Mana Steal (White) dice must never be offered"
            );
        }
        other => panic!("Expected SourceOpeningDieChoice with Green and Blue only, got {other:?}"),
    }
}

#[test]
fn source_opening_dual_owners_sequential_choices_remove_settled_die() {
    use mk_data::cards::CARD_WINGS_OF_WIND;
    const DIE_2: &str = "die_2";

    let (mut state, mut undo) = setup_three_player_dual_source_opening(
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SPACE_BENDING),
            CardId::from(CARD_WINGS_OF_WIND),
        ],
        vec![
            (DIE_0, ManaColor::Green),
            (DIE_1, ManaColor::Blue),
            (DIE_2, ManaColor::White),
        ],
    );
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ReturnInteractiveSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WINGS_OF_WIND)
    });
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        *a == LegalAction::ResolveChoice { choice_index: 0 }
    });

    // EndTurn opens choice for player_1 (LIFO) with [Green, Blue, White].
    apply_enumerated_for(&mut state, &mut undo, 2, |a| matches!(a, LegalAction::EndTurn));
    let p1_green_before = state.players[1].crystals.green;
    resolve_source_opening_die_choice_color(&mut state, &mut undo, 2, BasicManaColor::Green);
    assert_eq!(state.players[1].crystals.green, p1_green_before + 1);
    assert!(matches!(
        state.players[2].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_0
    ));

    // Resolving reroll removes DIE_0 (Green), so player_0's prompt offers ONLY [Blue, White].
    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::ResolveSourceOpeningReroll { reroll: false })
    });
    match &state.players[2].pending.active {
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { owner_id, options }) => {
            assert_eq!(owner_id.as_str(), TEST_PLAYER_0);
            let colors: Vec<_> = options.iter().map(|o| o.color).collect();
            assert_eq!(
                colors,
                vec![BasicManaColor::Blue, BasicManaColor::White],
                "already-settled Green die must not be offered for the second owner"
            );
        }
        other => panic!("Expected second SourceOpeningDieChoice, got {other:?}"),
    }
}

#[test]
fn source_opening_die_choice_offers_maxed_color_rejects_invalid_and_checkpoints_undo() {
    let (mut state, mut undo) = setup_source_opening_with_dice(vec![
        (DIE_0, ManaColor::Green, false),
        (DIE_1, ManaColor::Blue, false),
    ]);
    state.players[0].crystals.blue = 3;
    state.players[1].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SPACE_BENDING),
    ];
    activate_and_return_source_opening(&mut state, &mut undo, 1);

    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| matches!(a, LegalAction::EndTurn));
    assert!(!undo.can_undo(), "EndTurn must checkpoint undo before SourceOpeningDieChoice");

    // Both Green and maxed-out Blue must be offered.
    match &state.players[1].pending.active {
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { options, .. }) => {
            let colors: Vec<_> = options.iter().map(|o| o.color).collect();
            assert_eq!(colors, vec![BasicManaColor::Green, BasicManaColor::Blue]);
        }
        other => panic!("Expected SourceOpeningDieChoice, got {other:?}"),
    }

    // Out-of-range index must fail without mutating state, pending, crystals, or clearing undo.
    // Seed a synthetic snapshot to prove DeferredCheckpoint does NOT clear undo on Err, while
    // succeeding below DOES checkpoint it.
    let epoch = state.action_epoch;
    let crystals_before = state.players[0].crystals;
    let pure_mana_before = state.players[0].pure_mana.len();
    undo.save(&state);
    assert_eq!(undo.depth(), 1);
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 9 },
        epoch,
    );
    assert!(err.is_err(), "out-of-range SourceOpeningDieChoice must fail");
    assert_eq!(state.players[0].crystals, crystals_before);
    assert_eq!(state.players[0].pure_mana.len(), pure_mana_before);
    assert_eq!(undo.depth(), 1, "rejected SourceOpeningDieChoice must preserve undo stack");
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { .. })
    ));

    // Stale/ineligible die must fail without mutating pending, crystals, or undo stack.
    let mut stale_state = state.clone();
    let mut stale_undo = UndoStack::new();
    stale_undo.save(&stale_state);
    stale_state.players[1].used_die_ids.retain(|id| id.as_str() != DIE_1);
    let stale_err = apply_legal_action(
        &mut stale_state,
        &mut stale_undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    );
    assert!(stale_err.is_err(), "ineligible die in SourceOpeningDieChoice must fail");
    assert_eq!(stale_state.players[0].crystals, crystals_before);
    assert_eq!(stale_state.players[0].pure_mana.len(), pure_mana_before);
    assert_eq!(stale_undo.depth(), 1, "stale die rejection must preserve undo stack");
    assert!(matches!(
        stale_state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningDieChoice { .. })
    ));

    // Selecting maxed Blue overflows to a mana token on Goldyx, opens SourceOpeningReroll,
    // and enforces UndoPolicy::Checkpoint so Player 1 cannot undo past cross-player settlement.
    let res =
        resolve_source_opening_die_choice_color(&mut state, &mut undo, 1, BasicManaColor::Blue);
    assert!(
        !res.events
            .iter()
            .any(|e| matches!(e, mk_types::events::GameEvent::CrystalGained { .. })),
        "maxed Blue crystal overflow must not emit CrystalGained"
    );
    assert_eq!(state.players[0].crystals.blue, 3);
    assert_eq!(state.players[0].pure_mana.len(), pure_mana_before + 1);
    assert_eq!(state.players[0].pure_mana.last().unwrap().color, ManaColor::Blue);
    assert!(matches!(
        state.players[1].pending.active,
        Some(mk_types::pending::ActivePending::SourceOpeningReroll { ref die_id })
            if die_id.as_str() == DIE_1
    ));
    assert!(
        !undo.can_undo(),
        "ResolveChoice under SourceOpeningDieChoice must checkpoint undo"
    );
    let legal_after = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        !legal_after.actions.contains(&LegalAction::Undo),
        "Undo must not be legal after cross-player Source Opening crystal settlement"
    );
}

// ---- Howl of the Pack (Wolf's Howl) ----

#[test]
fn wolfs_howl_combat_usable_and_blocked_during_interaction() {
    let (mut state, _undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    let can_use = |s: &GameState| {
        enumerate_legal_actions(s, 0).actions.iter().any(|a| {
            matches!(
                a,
                LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
            )
        })
    };

    // Blocked while interacting.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    assert!(
        !can_use(&state),
        "Wolf's Howl must not be usable while interacting"
    );
    state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);

    // Usable across combat phases.
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(
        ENEMY_PROWLERS,
        1,
    ))];
    crate::combat::execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .unwrap();
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block, CombatPhase::Attack] {
        state.combat.as_mut().unwrap().phase = phase;
        assert!(
            can_use(&state),
            "Wolf's Howl must be usable during {phase:?} phase"
        );
    }
}

#[test]
fn wolfs_howl_counts_bonds_of_loyalty_empty_slot() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    // Level 1 = 1 slot + Bonds of Loyalty = 2 empty slots -> 4 + 2 = 6.
    let val = crate::card_play::get_effective_sideways_value(
        &state,
        0,
        false,
        DeedCardType::BasicAction,
        Some(BasicManaColor::Green),
    );
    assert_eq!(val, 6);
}

#[test]
fn wolfs_howl_places_in_center_and_returner_reduces_armor_and_attack() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);

    assert_eq!(state.interactive_skill_center.len(), 1);
    assert_eq!(
        state.interactive_skill_center[0].skill_id.as_str(),
        SKILL_WOLFHAWK_WOLFS_HOWL
    );
    assert!(state.players[0]
        .skill_flip_state
        .flipped_skills
        .iter()
        .any(|s| s.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL));

    switch_to_player_1(&mut state);
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(
        ENEMY_PROWLERS,
        1,
    ))];
    crate::combat::execute_enter_combat(&mut state, 1, &tokens, false, None, Default::default())
        .unwrap();

    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    assert!(state.interactive_skill_center.is_empty());

    let combat = state.combat.as_ref().unwrap();
    let enemy = &combat.enemies[0];
    let def = crate::combat_resolution::enemy_definition(enemy).unwrap();
    let pid = &state.players[1].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            enemy,
            def,
            &state.active_modifiers,
            pid,
            0,
        ),
        def.armor - 1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            enemy,
            def,
            0,
            &state.active_modifiers,
            pid,
        )
        .damage,
        def.attack - 1
    );
    assert!(
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL),
        "Returned interactive skill stays face-down for owner until round end"
    );
}

#[test]
fn wolfs_howl_interaction_gating_and_occupied_bonds_slot() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];

    // Peaceful Moment healing window also counts as interaction -> blocks enumeration.
    state.players[0]
        .flags
        .insert(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
    assert!(
        !enumerate_legal_actions(&state, 0).actions.iter().any(|a| {
            matches!(
                a,
                LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
            )
        }),
        "Wolf's Howl must not be usable during Peaceful Moment interaction window"
    );
    state.players[0]
        .flags
        .remove(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);

    // Direct UseSkill while IS_INTERACTING must return Err without consuming cooldown.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        },
        epoch,
    )
    .is_err());
    assert!(state.players[0].skill_cooldowns.used_this_round.is_empty());
    assert!(state.interactive_skill_center.is_empty());
    state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);

    // Activating outside interaction then entering interaction must NOT boost sideways Influence.
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    assert_eq!(
        crate::card_play::get_effective_sideways_value(
            &state,
            0,
            false,
            DeedCardType::BasicAction,
            Some(BasicManaColor::Green),
        ),
        1
    );
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::PlayCardSideways {
                sideways_as: SidewaysAs::Influence,
                ..
            }
        )
    });
    assert_eq!(state.players[0].influence_points, 1);

    // Bonds of Loyalty occupied vs empty: level 1 (1 normal + 1 Bonds = 2 slots) with 1 unit -> 1 empty -> 4 + 1 = 5.
    let (mut bonds_state, mut bonds_undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    bonds_state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    bonds_state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    activate_skill(&mut bonds_state, &mut bonds_undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    assert_eq!(
        crate::card_play::get_effective_sideways_value(
            &bonds_state,
            0,
            false,
            DeedCardType::BasicAction,
            Some(BasicManaColor::Green),
        ),
        5
    );
}

#[test]
fn wolfs_howl_returner_filtering_multi_enemy_multi_attack_and_clamping() {
    // 1. Multi-enemy [Prowlers, Diggers]: prompt Armor target -> prompt Attack target (different enemies, or same).
    let setup_return_combat = |enemy_ids: &[&str]| {
        let (mut state, mut undo) =
            setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
        activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
        switch_to_player_1(&mut state);
        let tokens: Vec<_> = enemy_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                mk_types::ids::EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32))
            })
            .collect();
        crate::combat::execute_enter_combat(
            &mut state,
            1,
            &tokens,
            false,
            None,
            Default::default(),
        )
        .unwrap();
        (state, undo)
    };

    let resolve_p1 = |s: &mut GameState, u: &mut UndoStack, choice_index: usize| {
        apply_enumerated_for(s, u, 1, |a| {
            *a == LegalAction::ResolveChoice { choice_index }
        });
    };

    let (mut state, mut undo) = setup_return_combat(&[ENEMY_PROWLERS, ENEMY_DIGGERS]);
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    // Armor step: choose Prowlers (index 0).
    assert!(matches!(
        &state.players[1].pending.active,
        Some(ActivePending::Choice(c))
            if matches!(c.resolution, mk_types::pending::ChoiceResolution::WolfsHowlArmorTarget { .. })
    ));
    resolve_p1(&mut state, &mut undo, 0);
    // Attack step: choose Diggers (index 1).
    assert!(matches!(
        &state.players[1].pending.active,
        Some(ActivePending::Choice(c))
            if matches!(c.resolution, mk_types::pending::ChoiceResolution::WolfsHowlAttackTarget { .. })
    ));
    resolve_p1(&mut state, &mut undo, 1);
    assert!(!state.players[1].pending.has_active());

    let combat = state.combat.as_ref().unwrap();
    let pid1 = &state.players[1].id;
    let prowlers_def = crate::combat_resolution::enemy_definition(&combat.enemies[0]).unwrap();
    let diggers_def = crate::combat_resolution::enemy_definition(&combat.enemies[1]).unwrap();
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            &combat.enemies[0],
            prowlers_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        prowlers_def.armor - 1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            &combat.enemies[0],
            prowlers_def,
            0,
            &state.active_modifiers,
            pid1,
        )
        .damage,
        prowlers_def.attack
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            &combat.enemies[1],
            diggers_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        diggers_def.armor
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            &combat.enemies[1],
            diggers_def,
            0,
            &state.active_modifiers,
            pid1,
        )
        .damage,
        diggers_def.attack - 1
    );

    // 2. [Shadow (ArcaneImmunity), Orc Summoners (Summon)]: both auto-target disjointly with zero prompts.
    let (mut state, mut undo) = setup_return_combat(&[ENEMY_SHADOW, ENEMY_ORC_SUMMONERS]);
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    assert!(!state.players[1].pending.has_active());
    let combat = state.combat.as_ref().unwrap();
    let pid1 = &state.players[1].id;
    let shadow_def = crate::combat_resolution::enemy_definition(&combat.enemies[0]).unwrap();
    let summoner_def = crate::combat_resolution::enemy_definition(&combat.enemies[1]).unwrap();
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            &combat.enemies[0],
            shadow_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        shadow_def.armor_elusive.unwrap()
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            &combat.enemies[0],
            shadow_def,
            0,
            &state.active_modifiers,
            pid1,
        )
        .damage,
        shadow_def.attack - 1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            &combat.enemies[1],
            summoner_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        summoner_def.armor - 1
    );

    // 3. [Prowlers, Shadow]: Prowlers auto-gets Armor -1, prompts Attack target [Prowlers, Shadow]; choose Shadow (index 1).
    let (mut state, mut undo) = setup_return_combat(&[ENEMY_PROWLERS, ENEMY_SHADOW]);
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    assert!(matches!(
        &state.players[1].pending.active,
        Some(ActivePending::Choice(c))
            if matches!(c.resolution, mk_types::pending::ChoiceResolution::WolfsHowlAttackTarget { ref eligible_enemy_ids } if eligible_enemy_ids.len() == 2)
    ));
    resolve_p1(&mut state, &mut undo, 1);
    let combat = state.combat.as_ref().unwrap();
    let pid1 = &state.players[1].id;
    let prowlers_def = crate::combat_resolution::enemy_definition(&combat.enemies[0]).unwrap();
    let shadow_def = crate::combat_resolution::enemy_definition(&combat.enemies[1]).unwrap();
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            &combat.enemies[0],
            prowlers_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        prowlers_def.armor - 1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            &combat.enemies[1],
            shadow_def,
            0,
            &state.active_modifiers,
            pid1,
        )
        .damage,
        shadow_def.attack - 1
    );

    // 4. [Hydra] (single enemy, 3 attacks): auto-applies Armor -1, prompts EnemyAttackIndex; choose attack 1.
    let (mut state, mut undo) = setup_return_combat(&[ENEMY_HYDRA]);
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    assert!(matches!(
        &state.players[1].pending.active,
        Some(ActivePending::Choice(c))
            if matches!(c.resolution, mk_types::pending::ChoiceResolution::EnemyAttackIndex { .. })
    ));
    resolve_p1(&mut state, &mut undo, 1);
    let combat = state.combat.as_ref().unwrap();
    let hydra = &combat.enemies[0];
    let hydra_def = crate::combat_resolution::enemy_definition(hydra).unwrap();
    let pid1 = &state.players[1].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            hydra,
            hydra_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        hydra_def.armor - 1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat, hydra, hydra_def, 0, &state.active_modifiers, pid1
        )
        .damage,
        2
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat, hydra, hydra_def, 1, &state.active_modifiers, pid1
        )
        .damage,
        1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat, hydra, hydra_def, 2, &state.active_modifiers, pid1
        )
        .damage,
        2
    );

    // 5. Clamping: Crystal Sprites (blocked Attack phase: armor 1 -> min 1; attack 0: damage 1 -> 0, and stays min 0 even with Curse -1).
    let (mut state, mut undo) = setup_return_combat(&[ENEMY_CRYSTAL_SPRITES]);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.enemies[0].is_blocked = true;
    }
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_KRANG_CURSE));
    // Apply Curse Attack -1 on attack 0 first (1 -> 0).
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_CURSE)
    });
    resolve_p1(&mut state, &mut undo, 0); // Attack -1
    resolve_p1(&mut state, &mut undo, 0); // Attack index 0
    // Now return Wolf's Howl and pick attack index 0 -> Armor stays 1 (min 1), Attack stays 0 (min 0).
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    resolve_p1(&mut state, &mut undo, 0); // Attack index 0
    let combat = state.combat.as_ref().unwrap();
    let sprites = &combat.enemies[0];
    let sprites_def = crate::combat_resolution::enemy_definition(sprites).unwrap();
    let pid1 = &state.players[1].id;
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            sprites,
            sprites_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        1,
        "Armor -1 must clamp at minimum 1"
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            sprites,
            sprites_def,
            0,
            &state.active_modifiers,
            pid1,
        )
        .damage,
        0,
        "Attack -1 must clamp at minimum 0"
    );
}

#[test]
fn wolfs_howl_center_lifecycle_mp_solo_round_end_and_undo() {
    // 1. Undo reverts owner UseSkill cleanly; ReturnInteractiveSkill creates an undo checkpoint;
    //    outside combat ReturnInteractiveSkill is NOT offered.
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert!(!state.active_modifiers.is_empty());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.interactive_skill_center.is_empty());
    assert!(state.active_modifiers.is_empty());
    assert!(state.players[0].skill_flip_state.flipped_skills.is_empty());
    assert!(state.players[0].skill_cooldowns.used_this_round.is_empty());

    // Re-activate, switch to player 1 outside combat -> not returnable until entering combat.
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    switch_to_player_1(&mut state);
    assert!(!enumerate_legal_actions(&state, 1).actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    }));
    let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(
        ENEMY_PROWLERS,
        1,
    ))];
    crate::combat::execute_enter_combat(&mut state, 1, &tokens, false, None, Default::default())
        .unwrap();
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    assert!(
        !undo.can_undo(),
        "ReturnInteractiveSkill must set an undo checkpoint"
    );

    // 2. Multiplayer owner next-turn expiration.
    let (mut mp_state, mut mp_undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    mp_state.source.dice.clear();
    mp_state.players[0].hand = vec![CardId::from(CARD_MARCH); 2];
    mp_state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
    mp_state.players[1].hand = vec![CardId::from(CARD_MARCH); 2];
    mp_state.players[1].deck = vec![CardId::from(CARD_MARCH); 5];
    activate_skill(&mut mp_state, &mut mp_undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    play_march_and_end_turn(&mut mp_state, &mut mp_undo, 0);
    assert_eq!(mp_state.interactive_skill_center.len(), 1);
    play_march_and_end_turn(&mut mp_state, &mut mp_undo, 1);
    assert!(
        mp_state.interactive_skill_center.is_empty(),
        "Owner's next turn start must expire unreturned Wolf's Howl"
    );

    // 3. Round end clears both center placement and flipped_skills.
    let (mut round_state, mut round_undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    round_state.source.dice.clear();
    // P1 already announced EoR, so P0 activates Wolf's Howl on their final turn and
    // the round transition itself must clear the active center placement.
    round_state.end_of_round_announced_by = Some(round_state.players[1].id.clone());
    round_state.players_with_final_turn = vec![round_state.players[0].id.clone()];
    round_state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    round_state.players[0].deck.clear();
    round_state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    round_state.players[1].deck = vec![CardId::from(CARD_MARCH); 4];
    activate_skill(&mut round_state, &mut round_undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    assert_eq!(round_state.interactive_skill_center.len(), 1);
    apply_enumerated_for(&mut round_state, &mut round_undo, 0, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(
        round_state.interactive_skill_center.len(),
        1,
        "Wolf's Howl must remain active in the center immediately before final EndTurn"
    );
    apply_enumerated_for(&mut round_state, &mut round_undo, 0, |a| {
        matches!(a, LegalAction::EndTurn)
    });
    assert_eq!(round_state.round, 2);
    assert!(round_state.interactive_skill_center.is_empty());
    assert!(round_state.players[0].skill_flip_state.flipped_skills.is_empty());

    // 4. Solo mode (first_reconnaissance: remove_interactive_skills = false):
    //    blocked on placement turn 0, allowed in combat on turn 1, expired on turn 2.
    let mut solo_state = crate::setup::try_create_solo_game_with_scenario(
        42,
        Hero::Wolfhawk,
        {
            let mut cfg = mk_data::scenarios::first_reconnaissance();
            cfg.enabled_expansions.push(mk_types::scoring::ExpansionId::LostLegion);
            cfg
        },
        mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
    )
    .unwrap();
    solo_state.round_phase = RoundPhase::PlayerTurns;
    solo_state.source.dice.clear();
    solo_state.players[0].skills = vec![SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL)];
    solo_state.players[0].hand = vec![CardId::from(CARD_MARCH); 3];
    solo_state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    let mut solo_undo = UndoStack::new();
    activate_skill(&mut solo_state, &mut solo_undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    assert_eq!(solo_state.interactive_skill_center.len(), 1);
    assert_eq!(solo_state.interactive_skill_center[0].placement_turn, 0);

    // Same turn (turn 0) in combat: owner cannot return yet.
    crate::combat::execute_enter_combat(
        &mut solo_state,
        0,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    assert!(!enumerate_legal_actions(&solo_state, 0).actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    }));
    solo_state.combat = None;

    // Advance to turn 1 -> surviving placement is returnable in combat.
    play_march_and_end_turn(&mut solo_state, &mut solo_undo, 0);
    assert_eq!(solo_state.turn_number, 1);
    assert_eq!(solo_state.interactive_skill_center.len(), 1);
    let mut solo_return_state = solo_state.clone();
    let mut solo_return_undo = UndoStack::new();
    crate::combat::execute_enter_combat(
        &mut solo_return_state,
        0,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
    apply_enumerated(&mut solo_return_state, &mut solo_return_undo, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });
    assert!(solo_return_state.interactive_skill_center.is_empty());

    // Advancing past turn 1 without returning expires placement on turn 2.
    play_march_and_end_turn(&mut solo_state, &mut solo_undo, 0);
    assert_eq!(solo_state.turn_number, 2);
    assert!(solo_state.interactive_skill_center.is_empty());
}

#[test]
fn wolfs_howl_not_returnable_out_of_turn_or_in_assign_damage() {
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH); 2];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
    state.players[1].hand = vec![CardId::from(CARD_MARCH); 2];
    state.players[1].deck = vec![CardId::from(CARD_MARCH); 5];

    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    assert_eq!(state.interactive_skill_center.len(), 1);

    let prowlers = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    let skill_id = SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL);
    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: skill_id.clone(),
    };

    // During Player 0's solo combat, non-active Player 1 must NOT be able to return Wolf's Howl.
    crate::combat::execute_enter_combat(&mut state, 0, &prowlers, false, None, Default::default())
        .unwrap();
    let p1_legal_out_of_turn = enumerate_legal_actions(&state, 1);
    assert!(
        !p1_legal_out_of_turn.actions.contains(&return_action),
        "Out-of-turn player must not see ReturnInteractiveSkill for Wolf's Howl during another player's solo combat"
    );
    assert!(
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &return_action,
            p1_legal_out_of_turn.epoch,
        )
        .is_err(),
        "Applying ReturnInteractiveSkill for Wolf's Howl out of turn must be rejected"
    );

    // End Player 0's combat & turn cleanly -> now Player 1 is the active player.
    state.combat = None;
    play_march_and_end_turn(&mut state, &mut undo, 0);
    assert_eq!(state.current_player_index, 1);

    // In Player 1's own combat: allowed in RangedSiege/Block/Attack, disallowed in AssignDamage.
    crate::combat::execute_enter_combat(&mut state, 1, &prowlers, false, None, Default::default())
        .unwrap();
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::RangedSiege
    );
    assert!(enumerate_legal_actions(&state, 1)
        .actions
        .contains(&return_action));

    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let p1_assign_damage = enumerate_legal_actions(&state, 1);
    assert!(
        !p1_assign_damage.actions.contains(&return_action),
        "Wolf's Howl must not be returnable during CombatPhase::AssignDamage"
    );
    assert!(
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &return_action,
            p1_assign_damage.epoch,
        )
        .is_err(),
        "Returning Wolf's Howl during AssignDamage must be rejected"
    );

    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(enumerate_legal_actions(&state, 1)
        .actions
        .contains(&return_action));
}

#[test]
fn wolfs_howl_parity_guards_and_dragon_summoner_filtering() {
    use mk_data::enemies::ENEMY_DRAGON_SUMMONER;
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    // 1. Execution parity: direct apply_legal_action(ReturnInteractiveSkill) must fail cleanly
    //    when a blocking PendingChoice or pending_cooperative_assault is active.
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    switch_to_player_1(&mut state);
    let prowlers = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    crate::combat::execute_enter_combat(&mut state, 1, &prowlers, false, None, Default::default())
        .unwrap();

    state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MARCH)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![mk_types::effect::CardEffect::Noop],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
    };
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(&mut state, &mut undo, 1, &return_action, epoch).is_err(),
        "Direct ReturnInteractiveSkill must reject while an immediate PendingChoice is active"
    );
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert!(state.players[1].pending.active.is_some());

    // 2. Dragon Summoner in RangedSiege has ArcaneImmunity (excluded from Armor -1) AND
    //    only Summon per-attack entries (must be excluded from Attack -1 as well).
    let (mut state, mut undo) =
        setup_two_player_with_skill(Hero::Wolfhawk, SKILL_WOLFHAWK_WOLFS_HOWL);
    activate_skill(&mut state, &mut undo, SKILL_WOLFHAWK_WOLFS_HOWL);
    switch_to_player_1(&mut state);
    let mixed = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DRAGON_SUMMONER, 1)),
    ];
    crate::combat::execute_enter_combat(&mut state, 1, &mixed, false, None, Default::default())
        .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            LegalAction::ReturnInteractiveSkill { skill_id }
                if skill_id.as_str() == SKILL_WOLFHAWK_WOLFS_HOWL
        )
    });

    assert!(
        state.players[1].pending.active.is_none(),
        "Dragon Summoner must not trigger Attack target or EnemyAttackIndex prompts"
    );
    let combat = state.combat.as_ref().unwrap();
    let pid1 = &state.players[1].id;
    let prowlers_def = crate::combat_resolution::enemy_definition(&combat.enemies[0]).unwrap();
    let dragon_summoner_def =
        crate::combat_resolution::enemy_definition(&combat.enemies[1]).unwrap();
    assert_eq!(
        crate::combat_resolution::effective_enemy_armor(
            combat,
            &combat.enemies[0],
            prowlers_def,
            &state.active_modifiers,
            pid1,
            0,
        ),
        prowlers_def.armor - 1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            &combat.enemies[0],
            prowlers_def,
            0,
            &state.active_modifiers,
            pid1,
        )
        .damage,
        prowlers_def.attack - 1
    );
    assert_eq!(
        crate::combat_resolution::effective_enemy_attack(
            combat,
            &combat.enemies[1],
            dragon_summoner_def,
            0,
            &state.active_modifiers,
            pid1,
        )
        .damage,
        0
    );
}





