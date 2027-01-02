//! Regression and control tests for counting fully blocked Summoners in
//! `ScalingFactor::PerEnemyBlocked` (Issue #1946).
//!
//! Per `docs/reference/advanced-actions.md` (Counterattack), `docs/rules/rulebook.md`
//! (Block §2a), `docs/reference/enemy-abilities.md` (Faction Leaders), and official
//! Mage Knight Compendium FAQ S4 & S6, blocking ALL monsters summoned by a Summoner
//! counts as blocking 1 enemy for `PerEnemyBlocked` (and blocking fewer than all,
//! skipping/cancelling a summon, or drawing from an empty pile counts as 0).

use mk_data::cards::{
    CARD_BURNING_SHIELD, CARD_CHARM, CARD_COUNTERATTACK, CARD_CURE, CARD_WHIRLWIND,
};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_DRAGON_SUMMONER, ENEMY_EARTH_ELEMENTAL, ENEMY_GARGOYLE, ENEMY_HYDRA,
    ENEMY_MEDUSA, ENEMY_MINOTAUR, ENEMY_MUMMY, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS,
    ENEMY_SHROUDED_NECROMANCERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    first_reconnaissance, realm_of_the_dead_solo, SCENARIO_FIRST_RECONNAISSANCE,
    SCENARIO_REALM_OF_THE_DEAD_SOLO,
};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{
        execute_enter_combat, execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions,
    },
    combat_resolution::{effective_enemy_armor, enemy_definition},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, CombatPhase, Faction, Hero, ManaColor, TimeOfDay},
    ids::{CardId, CombatInstanceId, EnemyTokenId},
    legal_action::LegalAction as A,
    pending::ActivePending,
    scoring::ExpansionId,
    state::{ElementalValues, GameState, ManaToken, ManaTokenSource},
};

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn advance_to_phase(state: &mut GameState, undo: &mut UndoStack, target: CombatPhase) {
    while let Some(phase) = state.combat.as_ref().map(|c| c.phase) {
        if phase == target {
            break;
        }
        if phase == CombatPhase::AssignDamage {
            assign_all_damage_to_hero(state, undo);
        }
        checked(state, undo, &A::EndCombatPhase);
    }
    assert_eq!(state.combat.as_ref().expect("in combat").phase, target);
}

fn assign_all_damage_to_hero(state: &mut GameState, undo: &mut UndoStack) {
    while let Some(action) = enumerate_legal_actions_with_undo(state, 0, undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, A::AssignDamageToHero { .. }))
    {
        checked(state, undo, &action);
    }
}

fn give_mana(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn give_block(state: &mut GameState, elements: ElementalValues) {
    state.players[0].combat_accumulator.block = elements.total();
    state.players[0].combat_accumulator.block_elements = elements;
}

fn block_attack(
    state: &mut GameState,
    undo: &mut UndoStack,
    enemy_instance_id: &CombatInstanceId,
    attack_index: usize,
    elements: ElementalValues,
) {
    give_block(state, elements);
    checked(
        state,
        undo,
        &A::DeclareBlock {
            enemy_instance_id: enemy_instance_id.clone(),
            attack_index,
        },
    );
}

fn find_enemy_id(state: &GameState, enemy_id: &str) -> CombatInstanceId {
    state
        .combat
        .as_ref()
        .expect("in combat")
        .enemies
        .iter()
        .find(|e| e.enemy_id.as_str() == enemy_id)
        .unwrap_or_else(|| panic!("expected enemy {enemy_id} in combat"))
        .instance_id
        .clone()
}

fn play_counterattack_basic(state: &mut GameState, undo: &mut UndoStack) -> u32 {
    state.players[0].hand = vec![CardId::from(CARD_COUNTERATTACK)];
    state.players[0].combat_accumulator.attack = Default::default();
    checked(
        state,
        undo,
        &A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_COUNTERATTACK),
        },
    );
    state.players[0].combat_accumulator.attack.normal
}

fn play_counterattack_powered(state: &mut GameState, undo: &mut UndoStack) -> u32 {
    state.players[0].hand = vec![CardId::from(CARD_COUNTERATTACK)];
    state.players[0].combat_accumulator.attack = Default::default();
    give_mana(state, ManaColor::Red);
    checked(
        state,
        undo,
        &A::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_COUNTERATTACK),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    assert!(
        state.players[0].pending.active.is_none(),
        "Counterattack powered should resolve immediately without pending payment"
    );
    state.players[0].combat_accumulator.attack.normal
}

fn setup_combat(
    enemies: &[&str],
    brown_draw: &[&str],
    green_draw: Option<&[&str]>,
) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    let mut state =
        create_solo_game_with_scenario(42, Hero::Tovak, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    state.source.dice.clear();
    state.players[0].crystals = Default::default();
    state.players[0].pure_mana.clear();

    state.enemy_tokens.brown_draw = brown_draw
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
        .collect();
    state.enemy_tokens.brown_discard.clear();

    if let Some(green) = green_draw {
        state.enemy_tokens.green_draw = green
            .iter()
            .enumerate()
            .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
            .collect();
        state.enemy_tokens.green_discard.clear();
    }

    let tokens: Vec<EnemyTokenId> = enemies
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
        .collect();
    execute_enter_combat(&mut state, 0, &tokens, false, None, EnterCombatOptions::default())
        .expect("enter combat");

    (state, undo)
}

#[test]
fn orc_summoners_blocked_summon_counts_for_counterattack_basic_and_powered() {
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
    block_attack(
        &mut state,
        &mut undo,
        &gargoyle_id,
        0,
        ElementalValues {
            physical: 5,
            ..ElementalValues::default()
        },
    );

    // Even before leaving Block, the parent Summoner already reflects full summon-block completion.
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_blocked,
        "Orc Summoners should be marked blocked as soon as its summoned Gargoyle is blocked"
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(state.combat.as_ref().unwrap().all_damage_blocked_this_phase);
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_blocked,
        "Orc Summoners should retain is_blocked after summoned Gargoyle is removed"
    );

    let mut powered_state = state.clone();
    let mut powered_undo = undo.clone();

    let basic_atk = play_counterattack_basic(&mut state, &mut undo);
    assert_eq!(
        basic_atk, 4,
        "Counterattack basic should grant 2 base + 2 for 1 blocked Summoner = 4"
    );

    let powered_atk = play_counterattack_powered(&mut powered_state, &mut powered_undo);
    assert_eq!(
        powered_atk, 7,
        "Counterattack powered should grant 4 base + 3 for 1 blocked Summoner = 7"
    );
}

#[test]
fn orc_summoners_unblocked_summon_counts_as_zero_for_counterattack() {
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);

    assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
    let basic_atk = play_counterattack_basic(&mut state, &mut undo);
    assert_eq!(
        basic_atk, 2,
        "Unblocked Orc Summoners should yield base Attack 2 only"
    );
}

#[test]
fn control_non_summoner_prowlers_blocked_counts_for_counterattack() {
    let (mut state, mut undo) = setup_combat(&[ENEMY_PROWLERS], &[], None);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    let prowlers_id = find_enemy_id(&state, ENEMY_PROWLERS);
    block_attack(
        &mut state,
        &mut undo,
        &prowlers_id,
        0,
        ElementalValues {
            physical: 4,
            ..ElementalValues::default()
        },
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);

    let mut powered_state = state.clone();
    let mut powered_undo = undo.clone();

    assert_eq!(play_counterattack_basic(&mut state, &mut undo), 4);
    assert_eq!(
        play_counterattack_powered(&mut powered_state, &mut powered_undo),
        7
    );
}

#[test]
fn dragon_summoner_both_summons_blocked_counts_as_one_enemy_not_two() {
    // Dragon Summoner summons 2 Brown enemies: Gargoyle (5 Phys) and Minotaur (5 Phys).
    let (mut state, mut undo) = setup_combat(
        &[ENEMY_DRAGON_SUMMONER],
        &[ENEMY_GARGOYLE, ENEMY_MINOTAUR],
        None,
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
    let minotaur_id = find_enemy_id(&state, ENEMY_MINOTAUR);

    block_attack(
        &mut state,
        &mut undo,
        &gargoyle_id,
        0,
        ElementalValues {
            physical: 5,
            ..ElementalValues::default()
        },
    );
    // After blocking only 1 of 2 summons, Dragon Summoner must NOT count as blocked.
    assert!(
        !state.combat.as_ref().unwrap().enemies[0].is_blocked,
        "Dragon Summoner must remain unblocked while 2nd summon is still unblocked"
    );

    block_attack(
        &mut state,
        &mut undo,
        &minotaur_id,
        0,
        ElementalValues {
            physical: 5,
            ..ElementalValues::default()
        },
    );
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_blocked,
        "Dragon Summoner should be marked blocked once both summons are blocked"
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    let mut powered_state = state.clone();
    let mut powered_undo = undo.clone();

    assert_eq!(
        play_counterattack_basic(&mut state, &mut undo),
        4,
        "Blocking both Dragon Summoner summons counts as 1 enemy (+2 -> 4, not +4 -> 6)"
    );
    assert_eq!(
        play_counterattack_powered(&mut powered_state, &mut powered_undo),
        7,
        "Counterattack powered should grant 4 + 3 = 7 (not 10)"
    );
}

#[test]
fn dragon_summoner_only_one_of_two_summons_blocked_counts_as_zero() {
    let (mut state, mut undo) = setup_combat(
        &[ENEMY_DRAGON_SUMMONER],
        &[ENEMY_GARGOYLE, ENEMY_MINOTAUR],
        None,
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
    block_attack(
        &mut state,
        &mut undo,
        &gargoyle_id,
        0,
        ElementalValues {
            physical: 5,
            ..ElementalValues::default()
        },
    );

    // Leave Minotaur unblocked and advance to Attack.
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(
        play_counterattack_basic(&mut state, &mut undo),
        2,
        "Blocking only 1 of Dragon Summoner's 2 summons must count as 0 blocked enemies"
    );
}

#[test]
fn skipped_summon_via_whirlwind_does_not_count_as_blocked() {
    // Single-summon Orc Summoners with Whirlwind on Gargoyle -> 0 blocked enemies.
    {
        let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        state.players[0].hand = vec![CardId::from(CARD_WHIRLWIND)];
        give_mana(&mut state, ManaColor::White);
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_WHIRLWIND),
            },
        );
        assert!(state.players[0].pending.active.is_none());

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            2,
            "Whirlwind-skipped summon is prevented, not blocked (FAQ S4)"
        );
    }

    // Dragon Summoner with 1 summon blocked and 1 summon skipped via Whirlwind -> 0 blocked.
    {
        let (mut state, mut undo) = setup_combat(
            &[ENEMY_DRAGON_SUMMONER],
            &[ENEMY_GARGOYLE, ENEMY_MINOTAUR],
            None,
        );
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
        block_attack(
            &mut state,
            &mut undo,
            &gargoyle_id,
            0,
            ElementalValues {
                physical: 5,
                ..ElementalValues::default()
            },
        );

        // Only Minotaur remains unblocked, so Whirlwind targets Minotaur automatically (or via choice).
        state.players[0].hand = vec![CardId::from(CARD_WHIRLWIND)];
        give_mana(&mut state, ManaColor::White);
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_WHIRLWIND),
            },
        );
        if let Some(ActivePending::SelectCombatEnemy { eligible_enemy_ids, .. }) =
            &state.players[0].pending.active
        {
            let minotaur_id = find_enemy_id(&state, ENEMY_MINOTAUR);
            let idx = eligible_enemy_ids
                .iter()
                .position(|id| id == minotaur_id.as_str())
                .expect("Minotaur eligible for Whirlwind");
            checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: idx });
        }

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            2,
            "Dragon Summoner with 1 blocked and 1 Whirlwind-skipped summon must count as 0"
        );
    }
}

#[test]
fn empty_summon_pile_does_not_count_summoner_as_blocked() {
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[], None);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    assert_eq!(
        state.combat.as_ref().unwrap().enemies.len(),
        1,
        "Empty brown pile should summon 0 monsters"
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(
        play_counterattack_basic(&mut state, &mut undo),
        2,
        "Summoner with empty summon pile did not attack and must count as 0 blocked"
    );
}

#[test]
fn chained_shrouded_necromancers_through_orc_summoners_counts_as_one() {
    // Shrouded Necromancers -> Orc Summoners -> Gargoyle: blocking Gargoyle blocks root Summoner.
    {
        let (mut state, mut undo) = setup_combat(
            &[ENEMY_SHROUDED_NECROMANCERS],
            &[ENEMY_GARGOYLE],
            Some(&[ENEMY_ORC_SUMMONERS]),
        );
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
        block_attack(
            &mut state,
            &mut undo,
            &gargoyle_id,
            0,
            ElementalValues {
                physical: 5,
                ..ElementalValues::default()
            },
        );
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);

        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            4,
            "Blocking chained summon Gargoyle should count root Shrouded Necromancers as 1"
        );
    }

    // Chained draw hitting empty downstream Brown pile leaves unreplaced 0-attack Orc Summoners
    // leaf; nothing attacked, so PerEnemyBlocked must remain 0.
    {
        let (mut state, mut undo) = setup_combat(
            &[ENEMY_SHROUDED_NECROMANCERS],
            &[],
            Some(&[ENEMY_ORC_SUMMONERS]),
        );
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);

        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            2,
            "Unreplaced 0-attack chained summoner leaf must count as 0 blocked enemies"
        );
    }
}

#[test]
fn cumbersome_zeroed_summon_counts_summoner_as_blocked() {
    // Orc Summoners -> Earth Elemental (4 Phys, Cumbersome): 4 Move reduces attack to 0.
    {
        let (mut state, mut undo) =
            setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_EARTH_ELEMENTAL], None);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let ee_id = find_enemy_id(&state, ENEMY_EARTH_ELEMENTAL);
        state.players[0].move_points = 4;
        for _ in 0..4 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: ee_id.clone(),
                },
            );
        }

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            4,
            "Reducing summoned Cumbersome enemy to 0 counts its Summoner as blocked"
        );
    }

    // Dragon Summoner -> Gargoyle (DeclareBlock) + Earth Elemental (4 Move Cumbersome) -> 1 blocked.
    {
        let (mut state, mut undo) = setup_combat(
            &[ENEMY_DRAGON_SUMMONER],
            &[ENEMY_GARGOYLE, ENEMY_EARTH_ELEMENTAL],
            None,
        );
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
        let ee_id = find_enemy_id(&state, ENEMY_EARTH_ELEMENTAL);

        block_attack(
            &mut state,
            &mut undo,
            &gargoyle_id,
            0,
            ElementalValues {
                physical: 5,
                ..ElementalValues::default()
            },
        );
        state.players[0].move_points = 4;
        for _ in 0..4 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: ee_id.clone(),
                },
            );
        }

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            4,
            "Dragon Summoner with 1 declared block + 1 Cumbersome-zeroed summon counts as 1"
        );
    }
}

#[test]
fn exploding_shield_on_summon_preserves_summoner_block_without_double_counting() {
    // 1. Orc Summoners -> Gargoyle blocked with Exploding Shield (destroys Gargoyle in Block):
    //    defeated Gargoyle remains in combat.enemies as SummonedReturned, yet Counterattack must
    //    count Orc Summoners ONCE (Attack 4, not 6 or 2).
    {
        let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
        state.time_of_day = TimeOfDay::Night;
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
        state.players[0].hand = vec![CardId::from(CARD_BURNING_SHIELD)];
        give_mana(&mut state, ManaColor::Red);
        give_mana(&mut state, ManaColor::Black);
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_BURNING_SHIELD),
                mana_color: Some(BasicManaColor::Red),
            },
        );
        // Burning Shield powered grants Fire Block 4; add 1 Physical to reach Gargoyle's 5.
        state.players[0].combat_accumulator.block += 1;
        state.players[0].combat_accumulator.block_elements.physical += 1;

        checked(
            &mut state,
            &mut undo,
            &A::DeclareBlock {
                enemy_instance_id: gargoyle_id,
                attack_index: 0,
            },
        );
        assert!(
            state
                .combat
                .as_ref()
                .unwrap()
                .enemies
                .iter()
                .any(|e| e.enemy_id.as_str() == ENEMY_GARGOYLE && e.is_defeated),
            "Exploding Shield should destroy summoned Gargoyle"
        );

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            4,
            "Exploding Shield on summon must count Orc Summoners once without double-counting"
        );
    }

    // 2. Dragon Summoner -> Gargoyle destroyed by Exploding Shield, Minotaur left unblocked:
    //    sync must run BEFORE unblocked Minotaur is pruned at AssignDamage -> Attack so Dragon
    //    Summoner is NOT falsely marked blocked by the surviving defeated Gargoyle entry.
    {
        let (mut state, mut undo) = setup_combat(
            &[ENEMY_DRAGON_SUMMONER],
            &[ENEMY_GARGOYLE, ENEMY_MINOTAUR],
            None,
        );
        state.time_of_day = TimeOfDay::Night;
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
        state.players[0].hand = vec![CardId::from(CARD_BURNING_SHIELD)];
        give_mana(&mut state, ManaColor::Red);
        give_mana(&mut state, ManaColor::Black);
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_BURNING_SHIELD),
                mana_color: Some(BasicManaColor::Red),
            },
        );
        state.players[0].combat_accumulator.block += 1;
        state.players[0].combat_accumulator.block_elements.physical += 1;
        checked(
            &mut state,
            &mut undo,
            &A::DeclareBlock {
                enemy_instance_id: gargoyle_id,
                attack_index: 0,
            },
        );

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut state, &mut undo),
            2,
            "Dragon Summoner with 1 Exploding-Shielded summon and 1 unblocked summon must count as 0"
        );
    }
}

#[test]
fn summoned_multi_attack_hydra_requires_all_three_attacks_blocked() {
    // Hydra has 3 Ice attacks of 3 each (Fire Block 3 blocks 1 attack cleanly).
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_HYDRA], None);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    let hydra_id = find_enemy_id(&state, ENEMY_HYDRA);
    for atk_idx in 0..2 {
        block_attack(
            &mut state,
            &mut undo,
            &hydra_id,
            atk_idx,
            ElementalValues {
                fire: 3,
                ..ElementalValues::default()
            },
        );
    }

    // Branch A: leave 3rd Hydra attack unblocked -> 0 blocked enemies.
    {
        let mut partial_state = state.clone();
        let mut partial_undo = undo.clone();
        advance_to_phase(&mut partial_state, &mut partial_undo, CombatPhase::Attack);
        assert!(!partial_state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut partial_state, &mut partial_undo),
            2
        );
    }

    // Branch B: block 3rd Hydra attack as well -> 1 blocked enemy.
    block_attack(
        &mut state,
        &mut undo,
        &hydra_id,
        2,
        ElementalValues {
            fire: 3,
            ..ElementalValues::default()
        },
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(play_counterattack_basic(&mut state, &mut undo), 4);
}

#[test]
fn dark_crusader_faction_leader_level_4_counts_as_one_only_when_both_summons_blocked() {
    let mut cfg = realm_of_the_dead_solo();
    cfg.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    cfg.initial_faction_leader_levels = [(Faction::DarkCrusaders, 4)].into_iter().collect();
    let mut state =
        create_solo_game_with_scenario(42, Hero::Tovak, cfg, SCENARIO_REALM_OF_THE_DEAD_SOLO);
    place_initial_tiles(&mut state);
    if let Some(dc) = state
        .enemy_tokens
        .faction_piles
        .get_mut(&Faction::DarkCrusaders)
    {
        dc.green_draw.clear();
        dc.green_discard.clear();
    }
    state.enemy_tokens.green_draw = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
    ];
    state.enemy_tokens.green_discard.clear();

    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    execute_enter_combat_entries(
        &mut state,
        0,
        &[CombatEnemyEntry::faction_leader(
            Faction::DarkCrusaders,
            4,
            None,
            true,
        )],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter leader combat");

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    let prowlers_id = find_enemy_id(&state, ENEMY_PROWLERS);
    let diggers_id = find_enemy_id(&state, ENEMY_DIGGERS);

    // Block only 1 of 2 summons -> leader NOT blocked (0).
    block_attack(
        &mut state,
        &mut undo,
        &prowlers_id,
        0,
        ElementalValues {
            physical: 4,
            ..ElementalValues::default()
        },
    );
    {
        let mut partial_state = state.clone();
        let mut partial_undo = undo.clone();
        advance_to_phase(&mut partial_state, &mut partial_undo, CombatPhase::Attack);
        assert!(!partial_state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut partial_state, &mut partial_undo),
            2
        );
    }

    // Block both summons -> leader counts as 1 blocked enemy (Attack 4, not 6).
    block_attack(
        &mut state,
        &mut undo,
        &diggers_id,
        0,
        ElementalValues {
            physical: 3,
            ..ElementalValues::default()
        },
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(play_counterattack_basic(&mut state, &mut undo), 4);
}

#[test]
fn mixed_combat_summoners_and_non_summoner_count_independently() {
    // 3 root enemies: Orc Summoners (1 summon), Dragon Summoner (2 summons), Prowlers (direct).
    // Brown pile is popped from the back (`Vec::pop`), so place 3 distinct Brown monsters.
    let (mut state, mut undo) = setup_combat(
        &[ENEMY_ORC_SUMMONERS, ENEMY_DRAGON_SUMMONER, ENEMY_PROWLERS],
        &[ENEMY_MUMMY, ENEMY_MINOTAUR, ENEMY_GARGOYLE],
        None,
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    let prowlers_id = find_enemy_id(&state, ENEMY_PROWLERS);
    let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
    let minotaur_id = find_enemy_id(&state, ENEMY_MINOTAUR);
    let mummy_id = find_enemy_id(&state, ENEMY_MUMMY);

    // Block Prowlers, Orc Summoners' Gargoyle, and ONLY 1 of Dragon Summoner's 2 summons.
    block_attack(
        &mut state,
        &mut undo,
        &prowlers_id,
        0,
        ElementalValues {
            physical: 4,
            ..ElementalValues::default()
        },
    );
    block_attack(
        &mut state,
        &mut undo,
        &gargoyle_id,
        0,
        ElementalValues {
            physical: 5,
            ..ElementalValues::default()
        },
    );
    block_attack(
        &mut state,
        &mut undo,
        &minotaur_id,
        0,
        ElementalValues {
            physical: 5,
            ..ElementalValues::default()
        },
    );

    // Branch A (leave Mummy unblocked): 2 blocked enemies (Prowlers + Orc Summoners).
    {
        let mut partial_state = state.clone();
        let mut partial_undo = undo.clone();
        advance_to_phase(&mut partial_state, &mut partial_undo, CombatPhase::Attack);
        let mut powered_state = partial_state.clone();
        let mut powered_undo = partial_undo.clone();
        assert_eq!(
            play_counterattack_basic(&mut partial_state, &mut partial_undo),
            6,
            "2 blocked enemies (Prowlers + Orc Summoners) -> Basic 2 + 4 = 6"
        );
        assert_eq!(
            play_counterattack_powered(&mut powered_state, &mut powered_undo),
            10,
            "2 blocked enemies -> Powered 4 + 6 = 10"
        );
    }

    // Branch B (block Mummy as well): 3 blocked enemies (+ Dragon Summoner).
    block_attack(
        &mut state,
        &mut undo,
        &mummy_id,
        0,
        ElementalValues {
            physical: 4,
            ..ElementalValues::default()
        },
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(
        play_counterattack_basic(&mut state, &mut undo),
        8,
        "3 blocked enemies (Prowlers + Orc Summoners + Dragon Summoner) -> Basic 2 + 6 = 8"
    );
}

#[test]
fn undo_declare_block_on_summon_reverts_summoner_blocked_status() {
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
    block_attack(
        &mut state,
        &mut undo,
        &gargoyle_id,
        0,
        ElementalValues {
            physical: 5,
            ..ElementalValues::default()
        },
    );
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);

    // Without Undo, Attack-phase Counterattack basic yields 4.
    {
        let mut kept_state = state.clone();
        let mut kept_undo = undo.clone();
        advance_to_phase(&mut kept_state, &mut kept_undo, CombatPhase::Attack);
        assert_eq!(play_counterattack_basic(&mut kept_state, &mut kept_undo), 4);
    }

    // With Undo, both Gargoyle and Orc Summoners revert to unblocked, so Counterattack yields 2.
    checked(&mut state, &mut undo, &A::Undo);
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(play_counterattack_basic(&mut state, &mut undo), 2);
}

#[test]
fn possess_on_summoned_enemy_does_not_count_summoner_as_blocked() {
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_MEDUSA], None);
    state.time_of_day = TimeOfDay::Night;
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

    state.players[0].hand = vec![CardId::from(CARD_CHARM)];
    give_mana(&mut state, ManaColor::White);
    give_mana(&mut state, ManaColor::Black);
    checked(
        &mut state,
        &mut undo,
        &A::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CHARM),
            mana_color: Some(BasicManaColor::White),
        },
    );
    assert!(state.players[0].pending.active.is_none());

    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal, 6,
        "Possess should grant Medusa's 6 Physical Attack in Attack phase"
    );

    // Playing Counterattack Basic should add only base Attack 2 (not +2 for prevented Summoner).
    state.players[0].hand = vec![CardId::from(CARD_COUNTERATTACK)];
    checked(
        &mut state,
        &mut undo,
        &A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_COUNTERATTACK),
        },
    );
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal, 8,
        "Possessed summon is prevented, not blocked: 6 from Possess + 2 base Counterattack = 8"
    );
}

#[test]
fn disease_in_attack_phase_reduces_fully_blocked_summoner_armor_only() {
    let effective_root_armor = |state: &GameState| -> u32 {
        let combat = state.combat.as_ref().unwrap();
        let enemy = &combat.enemies[0];
        let def = enemy_definition(enemy).unwrap();
        effective_enemy_armor(combat, enemy, def, &state.active_modifiers, &state.players[0].id, 0)
    };

    // 1. Orc Summoners (Armor 4) -> Gargoyle blocked -> Attack-phase Disease drops Armor 4 -> 1.
    {
        let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
        state.time_of_day = TimeOfDay::Night;
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
        block_attack(
            &mut state,
            &mut undo,
            &gargoyle_id,
            0,
            ElementalValues {
                physical: 5,
                ..ElementalValues::default()
            },
        );
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert_eq!(effective_root_armor(&state), 4);

        state.players[0].hand = vec![CardId::from(CARD_CURE)];
        give_mana(&mut state, ManaColor::Green);
        give_mana(&mut state, ManaColor::Black);
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_CURE),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        assert_eq!(
            effective_root_armor(&state),
            1,
            "Attack-phase Disease should reduce fully blocked Orc Summoners Armor to 1"
        );
    }

    // 2. Matched control: Orc Summoners (Armor 4, no Arcane Immunity) with unblocked Gargoyle
    //    must keep full Armor 4 against Attack-phase Disease.
    {
        let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
        state.time_of_day = TimeOfDay::Night;
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert_eq!(effective_root_armor(&state), 4);

        state.players[0].hand = vec![CardId::from(CARD_CURE)];
        give_mana(&mut state, ManaColor::Green);
        give_mana(&mut state, ManaColor::Black);
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_CURE),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        assert_eq!(
            effective_root_armor(&state),
            4,
            "Unblocked Orc Summoners must keep its full Armor 4 against Disease"
        );
    }

    // 3. Block-phase Disease while Orc Summoners is hidden does NOT target the hidden Summoner.
    {
        let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], &[ENEMY_GARGOYLE], None);
        state.time_of_day = TimeOfDay::Night;
        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);

        let gargoyle_id = find_enemy_id(&state, ENEMY_GARGOYLE);
        block_attack(
            &mut state,
            &mut undo,
            &gargoyle_id,
            0,
            ElementalValues {
                physical: 5,
                ..ElementalValues::default()
            },
        );

        state.players[0].hand = vec![CardId::from(CARD_CURE)];
        give_mana(&mut state, ManaColor::Green);
        give_mana(&mut state, ManaColor::Black);
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_CURE),
                mana_color: Some(BasicManaColor::Green),
            },
        );

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert_eq!(
            effective_root_armor(&state),
            4,
            "Hidden Orc Summoners must not be targeted by Disease cast during Block phase"
        );
    }
}

#[test]
fn dark_crusader_leader_with_one_attacking_summon_and_one_exhausted_chained_summoner_leaf() {
    // Dark Crusader Level 4 draws [Green, Green]: Prowlers (attacking) + Orc Summoners (brown pile
    // empty -> unreplaced 0-attack leaf). Blocking the sole attacking summon Prowlers must count
    // Dark Crusader as blocked; leaving Prowlers unblocked must count as 0.
    let mut cfg = realm_of_the_dead_solo();
    cfg.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    cfg.initial_faction_leader_levels = [(Faction::DarkCrusaders, 4)].into_iter().collect();
    let mut state =
        create_solo_game_with_scenario(42, Hero::Tovak, cfg, SCENARIO_REALM_OF_THE_DEAD_SOLO);
    place_initial_tiles(&mut state);
    if let Some(dc) = state
        .enemy_tokens
        .faction_piles
        .get_mut(&Faction::DarkCrusaders)
    {
        dc.green_draw.clear();
        dc.green_discard.clear();
        dc.brown_draw.clear();
        dc.brown_discard.clear();
    }
    state.enemy_tokens.green_draw = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1)),
    ];
    state.enemy_tokens.green_discard.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();

    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    execute_enter_combat_entries(
        &mut state,
        0,
        &[CombatEnemyEntry::faction_leader(
            Faction::DarkCrusaders,
            4,
            None,
            true,
        )],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter leader combat");

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    let prowlers_id = find_enemy_id(&state, ENEMY_PROWLERS);

    // Control: leave Prowlers unblocked -> 0 blocked enemies.
    {
        let mut unblocked_state = state.clone();
        let mut unblocked_undo = undo.clone();
        advance_to_phase(&mut unblocked_state, &mut unblocked_undo, CombatPhase::Attack);
        assert!(!unblocked_state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            play_counterattack_basic(&mut unblocked_state, &mut unblocked_undo),
            2
        );
    }

    // Block Prowlers -> the unreplaced 0-attack Orc Summoners leaf does not block completion.
    block_attack(
        &mut state,
        &mut undo,
        &prowlers_id,
        0,
        ElementalValues {
            physical: 4,
            ..ElementalValues::default()
        },
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(play_counterattack_basic(&mut state, &mut undo), 4);
}
