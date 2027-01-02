// Standalone Rotation 2 audit experiment for the `combat-order` topic.
//
// Passing controls (clean verified interactions across all 6 hypotheses):
// 1. control_elusive_cancellation_vs_zeroing_and_multi_attack
// 2. control_vampiric_unit_wounds_fortitude_poison_and_damage_reduction
// 3. control_cumbersome_applies_before_brutal_and_swift
// 4. control_coldfire_vs_unit_resistances_and_order_invariance
// 5. control_summoner_ranged_defeat_and_zero_fame_defeat_hooks
//
// Independent reproducible failures (each paired with a 1-variable control):
// 6. bug_summon_green_does_not_chain_summoned_summoner
// 7. bug_ice_shield_powered_legal_and_reduces_armor_in_ranged_siege
// 8. bug_ice_shield_powered_reduces_armor_of_attack_skipped_enemy_in_block
// 9. bug_defend_auto_assignment_depends_on_enemy_array_order
// 10. bug_cumbersome_spend_move_locks_to_first_attack_index
// 11. bug_counterattack_ignores_blocked_summoner_attack
// 12. bug_possess_on_summoned_enemy_allows_attacking_its_own_summoner
// 13. bug_disease_in_block_phase_misses_cumbersome_zeroed_enemy

use mk_data::cards::{
    CARD_BANNER_OF_FEAR, CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_PROTECTION,
    CARD_BOW_OF_STARSDAWN, CARD_BURNING_SHIELD, CARD_CHARM, CARD_COUNTERATTACK, CARD_CURE,
    CARD_DETERMINATION, CARD_DODGE_AND_WEAVE, CARD_FIREBALL, CARD_ICE_SHIELD, CARD_MARCH,
    CARD_RAGE, CARD_SHIELD_BASH, CARD_STAMINA, CARD_SWORD_OF_JUSTICE, CARD_WHIRLWIND, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CORRUPTED_PRIESTS, ENEMY_CRYSTAL_SPRITES, ENEMY_CURSED_HAGS, ENEMY_EARTH_ELEMENTAL,
    ENEMY_ELEMENTAL_PRIESTS, ENEMY_ELVEN_PROTECTORS, ENEMY_GARGOYLE, ENEMY_ORC_SUMMONERS,
    ENEMY_ORC_TRACKER, ENEMY_PROWLERS, ENEMY_SHROUDED_NECROMANCERS, ENEMY_SKELETAL_WARRIORS,
    ENEMY_VAMPIRE, ENEMY_WOLF_RIDERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE};
use mk_data::skills::{SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_KRANG_BATTLE_HARDENED};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_FIRE_MAGES, UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST, UNIT_ICE_MAGES,
    UNIT_PEASANTS,
};
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    combat_resolution::{effective_enemy_armor, enemy_definition},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, CombatPhase, Hero, ManaColor, TimeOfDay, UnitState},
    ids::{CardId, EnemyTokenId, SkillId, UnitId, UnitInstanceId},
    legal_action::LegalAction as A,
    scoring::ExpansionId,
    state::{BannerAttachment, GameState, ManaToken, ManaTokenSource, PlayerUnit},
};

const UNIT_INST_0: &str = "unit_inst_0";
const UNIT_INST_1: &str = "unit_inst_1";

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    legal.actions.into_iter().find(pred).unwrap_or_else(|| {
        let all = enumerate_legal_actions_with_undo(state, 0, undo).actions;
        panic!("expected matching legal action; available: {all:?}");
    })
}

fn play_determination_basic_block(state: &mut GameState, undo: &mut UndoStack) {
    let play_det = find_checked(state, undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
    });
    checked(state, undo, &play_det);
    // Determination basic is Choice([GainAttack(2), GainBlock(2)]); select Block (option 1) if prompted.
    if state.players[0].pending.active.is_some() {
        checked(state, undo, &A::ResolveChoice { choice_index: 1 });
    }
}

fn make_unit(instance_id: &str, unit_id: &str, level: u8) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn mana_token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

fn setup_solo_combat_with_options(
    seed: u32,
    hero: Hero,
    expansions: Vec<ExpansionId>,
    enemies: &[&str],
    options: EnterCombatOptions,
) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = expansions;
    let mut state =
        create_solo_game_with_scenario(seed, hero, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    // Clear Source dice so mana payments use explicit pure_mana tokens without triggering ManaSourceSelection.
    state.source.dice.clear();
    let tokens: Vec<EnemyTokenId> = enemies
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
        .collect();
    execute_enter_combat(&mut state, 0, &tokens, false, None, options).expect("enter combat");
    (state, undo)
}

fn setup_solo_combat(
    seed: u32,
    hero: Hero,
    expansions: Vec<ExpansionId>,
    enemies: &[&str],
) -> (GameState, UndoStack) {
    setup_solo_combat_with_options(seed, hero, expansions, enemies, EnterCombatOptions::default())
}

fn advance_to_phase(state: &mut GameState, undo: &mut UndoStack, target: CombatPhase) {
    while let Some(phase) = state.combat.as_ref().map(|c| c.phase) {
        if phase == target {
            break;
        }
        checked(state, undo, &A::EndCombatPhase);
    }
}

fn hand_wounds(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn discard_wounds(state: &GameState) -> usize {
    state.players[0]
        .discard
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn current_enemy_armor(state: &GameState, enemy_idx: usize) -> u32 {
    let combat = state.combat.as_ref().expect("in combat");
    let enemy = &combat.enemies[enemy_idx];
    let def = enemy_definition(enemy).expect("enemy def");
    effective_enemy_armor(
        combat,
        enemy,
        def,
        &state.active_modifiers,
        &state.players[0].id,
        0,
    )
}

// =============================================================================
// PASSING CONTROLS
// =============================================================================

#[test]
fn control_elusive_cancellation_vs_zeroing_and_multi_attack() {
    // 1. Orc Tracker (Elusive 3/6) + Whirlwind (EnemySkipAttack) -> keeps higher armor 6 in Attack.
    {
        let (mut s, mut u) = setup_solo_combat(
            301,
            Hero::Tovak,
            vec![ExpansionId::LostLegion],
            &[ENEMY_ORC_TRACKER],
        );
        s.players[0].hand = vec![CardId::from(CARD_WHIRLWIND), CardId::from(CARD_MARCH)];
        s.players[0].pure_mana = vec![mana_token(ManaColor::White)];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);
        let cast_whirlwind = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND)
        });
        checked(&mut s, &mut u, &cast_whirlwind);
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        assert_eq!(
            current_enemy_armor(&s, 0),
            6,
            "Whirlwind (EnemySkipAttack) must NOT lower Elusive armor"
        );
    }

    // 2. Crystal Sprites (2x1 Ice, Elusive 1/2): Banner of Fear cancels attack 0 + DeclareBlock on attack 1
    //    -> NOT all attacks blocked, keeps higher armor 2 in Attack.
    {
        let (mut s, mut u) = setup_solo_combat(
            302,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_CRYSTAL_SPRITES],
        );
        s.players[0].units.push(make_unit(UNIT_INST_0, UNIT_PEASANTS, 1));
        s.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FEAR),
            unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            is_used_this_round: false,
        });
        s.players[0].hand = vec![CardId::from(CARD_DETERMINATION), CardId::from(CARD_MARCH)];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);

        let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        checked(
            &mut s,
            &mut u,
            &A::UseBannerFear {
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
                enemy_instance_id: enemy_id.clone(),
                attack_index: 0,
            },
        );
        // Play Determination basic (2 Physical block -> 1 effective vs Ice) and block attack 1.
        play_determination_basic_block(&mut s, &mut u);
        checked(
            &mut s,
            &mut u,
            &A::DeclareBlock {
                enemy_instance_id: enemy_id,
                attack_index: 1,
            },
        );
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        assert_eq!(
            current_enemy_armor(&s, 0),
            2,
            "Cancelling 1 of 2 attacks with Banner of Fear must keep Crystal Sprites at Elusive armor 2"
        );
    }

    // 3. Crystal Sprites (2x1 Ice, Elusive 1/2): Dodge and Weave zeroes attack 0 + DeclareBlock on attack 1
    //    -> ALL attacks blocked, drops to lower armor 1 in Attack.
    {
        let (mut s, mut u) = setup_solo_combat(
            303,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_CRYSTAL_SPRITES],
        );
        s.players[0].hand = vec![
            CardId::from(CARD_DODGE_AND_WEAVE),
            CardId::from(CARD_DETERMINATION),
        ];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);

        let play_daw = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE)
        });
        checked(&mut s, &mut u, &play_daw);
        checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 }); // attack 0 -> 0 Ice

        play_determination_basic_block(&mut s, &mut u);
        let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        checked(
            &mut s,
            &mut u,
            &A::DeclareBlock {
                enemy_instance_id: enemy_id,
                attack_index: 1,
            },
        );
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        assert_eq!(
            current_enemy_armor(&s, 0),
            1,
            "Zeroing attack 0 with Dodge and Weave + blocking attack 1 must drop Crystal Sprites to lower armor 1"
        );
    }
}

#[test]
fn control_vampiric_unit_wounds_fortitude_poison_and_damage_reduction() {
    // Vampire (5 Phys, Vampiric, Elusive 5/10) inside a Green City (grants Poison to Physical attack).
    let green_city_opts = || EnterCombatOptions {
        city_color: Some(BasicManaColor::Green),
        ..EnterCombatOptions::default()
    };

    // 1. Peasants (Armor 3) with Banner of Fortitude + Hero (Armor 2):
    //    Fortitude negates unit wound & Poison -> +0 Vampiric from unit.
    //    Carryover 2 damage -> Hero takes 1 hand wound + 1 Poison discard wound -> +1 Vampiric (NOT +2).
    {
        let (mut s, mut u) = setup_solo_combat_with_options(
            304,
            Hero::Krang,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_VAMPIRE],
            green_city_opts(),
        );
        s.combat.as_mut().unwrap().enemies[0].is_required_for_conquest = true;
        s.players[0].units.push(make_unit(UNIT_INST_0, UNIT_PEASANTS, 1));
        s.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            is_used_this_round: false,
        });
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            },
        );
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
        );
        assert!(!s.players[0].units[0].wounded);
        assert!(!s.players[0].units[0].poisoned);
        assert_eq!(hand_wounds(&s), 1);
        assert_eq!(discard_wounds(&s), 1);
        let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.as_str();
        assert_eq!(
            s.combat.as_ref().unwrap().vampiric_armor_bonus.get(enemy_id).copied().unwrap_or(0),
            1,
            "Vampiric must gain +1 for 1 Hero hand wound, +0 for Fortitude-negated unit, +0 for Poison discard"
        );
    }

    // 2. Same setup + Krang Battle Hardened (-2 Physical on Hero):
    //    Carryover 2 reduced to 0 -> 0 hand wounds -> +0 Vampiric total.
    {
        let (mut s, mut u) = setup_solo_combat_with_options(
            305,
            Hero::Krang,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_VAMPIRE],
            green_city_opts(),
        );
        s.combat.as_mut().unwrap().enemies[0].is_required_for_conquest = true;
        s.players[0].skills.push(SkillId::from(SKILL_KRANG_BATTLE_HARDENED));
        s.players[0].units.push(make_unit(UNIT_INST_0, UNIT_PEASANTS, 1));
        s.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            is_used_this_round: false,
        });
        checked(
            &mut s,
            &mut u,
            &A::UseSkill {
                skill_id: SkillId::from(SKILL_KRANG_BATTLE_HARDENED),
            },
        );
        checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 }); // -2 Physical
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            },
        );
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
        );
        assert_eq!(hand_wounds(&s), 0);
        assert_eq!(discard_wounds(&s), 0);
        let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.as_str();
        assert_eq!(
            s.combat.as_ref().unwrap().vampiric_armor_bonus.get(enemy_id).copied().unwrap_or(0),
            0,
            "Vampiric must gain +0 when Battle Hardened reduces carryover to 0"
        );
    }

    // 3. Two unwounded units (Peasants Armor 3 + Herbalists Armor 2) absorb Vampire's 5 Phys (with Green City Poison):
    //    Both units wounded (2 wounds each on unit from Poison, still 1 unit each) -> +2 Vampiric.
    {
        let (mut s, mut u) = setup_solo_combat_with_options(
            306,
            Hero::Krang,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_VAMPIRE],
            green_city_opts(),
        );
        s.combat.as_mut().unwrap().enemies[0].is_required_for_conquest = true;
        s.players[0].units.push(make_unit(UNIT_INST_0, UNIT_PEASANTS, 1));
        s.players[0].units.push(make_unit(UNIT_INST_1, UNIT_HERBALIST, 1));
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            },
        );
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_1),
            },
        );
        assert!(s.players[0].units[0].wounded && s.players[0].units[0].poisoned);
        assert!(s.players[0].units[1].wounded && s.players[0].units[1].poisoned);
        assert_eq!(hand_wounds(&s), 0);
        let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.as_str();
        assert_eq!(
            s.combat.as_ref().unwrap().vampiric_armor_bonus.get(enemy_id).copied().unwrap_or(0),
            2,
            "Vampiric must gain +1 per wounded unit (+2 total), not per Poison wound card"
        );
    }
}

#[test]
fn control_cumbersome_applies_before_brutal_and_swift() {
    // 1. Earth Elemental (4 Phys, Cumbersome, Brutal) vs Hero Armor 2:
    //    0 Move: 4 * 2 = 8 dmg -> 4 wounds.
    //    1 Move: (4 - 1) * 2 = 6 dmg -> 3 wounds (Cumbersome reduces BEFORE Brutal doubles).
    let run_earth = |spend_move: bool| {
        let (mut s, mut u) = setup_solo_combat(
            307,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_EARTH_ELEMENTAL],
        );
        s.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);
        if spend_move {
            let play_march = find_checked(&s, &u, |a| {
                matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
            });
            checked(&mut s, &mut u, &play_march);
            let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
            checked(
                &mut s,
                &mut u,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: enemy_id,
                },
            );
        }
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        hand_wounds(&s)
    };
    assert_eq!(run_earth(false), 4);
    assert_eq!(run_earth(true), 3);

    // 2. Wolf Riders (3 Phys, Swift) + Nature's Vengeance (-1 -> 2 Phys, Cumbersome) + 1 Move (2 -> 1):
    //    Swift doubles remaining 1 -> required block = 2 (Determination basic Block 2 succeeds!).
    {
        let (mut s, mut u) = setup_solo_combat(
            308,
            Hero::Braevalar,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_WOLF_RIDERS],
        );
        s.players[0]
            .skills
            .push(SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE));
        s.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_DETERMINATION),
        ];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);
        checked(
            &mut s,
            &mut u,
            &A::UseSkill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
            },
        );
        let play_march = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        checked(&mut s, &mut u, &play_march);
        let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        checked(
            &mut s,
            &mut u,
            &A::SpendMoveOnCumbersome {
                enemy_instance_id: enemy_id.clone(),
            },
        );
        play_determination_basic_block(&mut s, &mut u);
        checked(
            &mut s,
            &mut u,
            &A::DeclareBlock {
                enemy_instance_id: enemy_id,
                attack_index: 0,
            },
        );
        assert!(s.combat.as_ref().unwrap().enemies[0].is_blocked);
    }
}

#[test]
fn control_coldfire_vs_unit_resistances_and_order_invariance() {
    // Corrupted Priests (4 ColdFire) against single-element vs dual-element resistant units.
    let assign_coldfire_to = |unit_id: &str, level: u8, with_banner_protection: bool| {
        let (mut s, mut u) = setup_solo_combat(
            309,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_CORRUPTED_PRIESTS],
        );
        s.players[0].units.push(make_unit(UNIT_INST_0, unit_id, level));
        if with_banner_protection {
            s.players[0].attached_banners.push(BannerAttachment {
                banner_id: CardId::from(CARD_BANNER_OF_PROTECTION),
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
                is_used_this_round: false,
            });
        }
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            },
        );
        let unit = &s.players[0].units[0];
        (unit.wounded, unit.used_resistance_this_combat, hand_wounds(&s))
    };

    // Fire-only (Fire Mages, Armor 4) and Ice-only (Ice Mages, Armor 4) do NOT resist ColdFire -> wounded.
    assert_eq!(assign_coldfire_to(UNIT_FIRE_MAGES, 3, false), (true, false, 0));
    assert_eq!(assign_coldfire_to(UNIT_ICE_MAGES, 3, false), (true, false, 0));
    // Both Fire + Ice (Altem Mages Armor 5; Peasants Armor 3 + Banner of Protection +1 Armor & Fire+Ice) -> resisted!
    assert_eq!(assign_coldfire_to(UNIT_ALTEM_MAGES, 4, false), (false, true, 0));
    assert_eq!(assign_coldfire_to(UNIT_PEASANTS, 1, true), (false, true, 0));

    // Order-invariance swapping [Corrupted Priests (4 ColdFire), Cursed Hags (3 Phys Poison)]
    // across Altem Mages (Fire+Ice) and Guardian Golems (Phys).
    let run_pair = |enemies: &[&str], targets: &[&str]| {
        let (mut s, mut u) = setup_solo_combat(
            310,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            enemies,
        );
        s.players[0].units.push(make_unit(UNIT_INST_0, UNIT_ALTEM_MAGES, 4));
        s.players[0].units.push(make_unit(UNIT_INST_1, UNIT_GUARDIAN_GOLEMS, 2));
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        for (ei, uid) in targets.iter().enumerate() {
            checked(
                &mut s,
                &mut u,
                &A::AssignDamageToUnit {
                    enemy_index: ei,
                    attack_index: 0,
                    unit_instance_id: UnitInstanceId::from(*uid),
                },
            );
        }
        (
            hand_wounds(&s),
            discard_wounds(&s),
            s.players[0]
                .units
                .iter()
                .map(|un| (un.instance_id.clone(), un.wounded, un.poisoned, un.used_resistance_this_combat))
                .collect::<Vec<_>>(),
        )
    };
    let ab = run_pair(&[ENEMY_CORRUPTED_PRIESTS, ENEMY_CURSED_HAGS], &[UNIT_INST_0, UNIT_INST_1]);
    let ba = run_pair(&[ENEMY_CURSED_HAGS, ENEMY_CORRUPTED_PRIESTS], &[UNIT_INST_1, UNIT_INST_0]);
    assert_eq!(ab, ba);
    assert_eq!(ab.0, 0);
    assert!(!ab.2[0].1 && ab.2[0].3);
    assert!(!ab.2[1].1 && !ab.2[1].2 && ab.2[1].3);
}

#[test]
fn control_summoner_ranged_defeat_and_zero_fame_defeat_hooks() {
    // 1. Defeating Orc Summoners (Armor 4) in RangedSiege ends combat without summoning.
    {
        let (mut s, mut u) = setup_solo_combat(311, Hero::Tovak, vec![], &[ENEMY_ORC_SUMMONERS]);
        s.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))];
        s.players[0].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_MARCH)];
        s.players[0].pure_mana = vec![mana_token(ManaColor::Red)];
        let cast_fb = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FIREBALL)
        });
        checked(&mut s, &mut u, &cast_fb);
        checked(&mut s, &mut u, &A::SubsetSelect { index: 0 });
        checked(&mut s, &mut u, &A::ResolveAttack);
        checked(&mut s, &mut u, &A::EndCombatPhase);
        assert!(s.combat.is_none(), "defeating Orc Summoners in RangedSiege must end combat");
        assert_eq!(
            s.enemy_tokens.brown_draw.len(),
            1,
            "Brown draw pile must remain untouched when summoner dies in RangedSiege"
        );
    }

    // 2. Destroying a summoned Gargoyle via Exploding Shield (Burning Shield powered) while
    //    Sword of Justice (FamePerEnemyDefeated) & Bow of Starsdawn (BowPhaseFameTracking)
    //    are active awards 0 Fame and does NOT collapse combat while Orc Summoners is hidden.
    {
        let (mut s, mut u) = setup_solo_combat(312, Hero::Tovak, vec![], &[ENEMY_ORC_SUMMONERS]);
        s.time_of_day = TimeOfDay::Night;
        s.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))];
        s.players[0].fame = 0;
        s.players[0].hand = vec![
            CardId::from(CARD_SWORD_OF_JUSTICE),
            CardId::from(CARD_BOW_OF_STARSDAWN),
            CardId::from(CARD_BURNING_SHIELD),
            CardId::from(CARD_DETERMINATION),
        ];
        s.players[0].pure_mana = vec![
            mana_token(ManaColor::Red),
            mana_token(ManaColor::Black),
        ];
        // Activate Sword of Justice powered (FamePerEnemyDefeated) in RangedSiege.
        let play_soj = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWORD_OF_JUSTICE)
        });
        checked(&mut s, &mut u, &play_soj);
        // Transition to Block -> Orc Summoners summons Gargoyle (5 Phys).
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);
        assert_eq!(s.combat.as_ref().unwrap().enemies.len(), 2);
        // Cast Exploding Shield (Fire Block 4 + Destroy on block) + Determination basic Block 2 = 6 >= 5.
        let cast_es = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_BURNING_SHIELD)
        });
        checked(&mut s, &mut u, &cast_es);
        play_determination_basic_block(&mut s, &mut u);
        let summon_id = s.combat.as_ref().unwrap().enemies[1].instance_id.clone();
        checked(
            &mut s,
            &mut u,
            &A::DeclareBlock {
                enemy_instance_id: summon_id,
                attack_index: 0,
            },
        );
        assert!(s.combat.as_ref().unwrap().enemies[1].is_defeated);
        assert_eq!(s.players[0].fame, 0, "Defeating summoned enemy must award 0 Fame even with Sword of Justice");
        // Advance Block -> AssignDamage -> Attack: combat must NOT collapse (Orc Summoners returns).
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        assert!(s.combat.is_some());
        assert!(!s.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
        assert!(!s.combat.as_ref().unwrap().enemies[0].is_defeated);
    }
}

// =============================================================================
// REPRODUCIBLE FAILING BUG CHECKS (EACH PAIRED WITH A 1-VARIABLE CONTROL)
// =============================================================================

#[test]
fn bug_summon_green_does_not_chain_summoned_summoner() {
    // Shades of Tezla rulebook / Compendium S2 / closed #427:
    // When Shrouded Necromancers (SummonGreen) draws another summoner (Orc Summoners or
    // Shrouded Necromancers), that summoned summoner must recursively resolve its own Summon
    // (drawing a Brown monster for Orc Summoners) instead of sitting idle with 0 attack.
    let run_shrouded = |top_green: &str| {
        let (mut s, mut u) = setup_solo_combat(
            320,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_SHROUDED_NECROMANCERS],
        );
        // Deterministic draw piles: top of Green draw = `top_green`; top of Brown draw = Gargoyle (5 Phys).
        s.enemy_tokens.green_draw = vec![EnemyTokenId::from(format_enemy_token_id(top_green, 1))];
        s.enemy_tokens.brown_draw =
            vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))];
        s.enemy_tokens.green_discard.clear();
        s.enemy_tokens.brown_discard.clear();

        // RangedSiege -> Block triggers resolve_summons.
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);
        let active_attackers_in_block: Vec<String> = s
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .filter(|e| !e.is_summoner_hidden && !e.is_defeated)
            .map(|e| e.enemy_id.as_str().to_string())
            .collect();

        // Skip blocking -> AssignDamage auto-assigns unblocked damage to Armor 2 Hero.
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        (active_attackers_in_block, hand_wounds(&s), s.enemy_tokens.brown_draw.len())
    };

    // Passing control (1 variable changed = non-summoner Green token Skeletal Warriors, 3 Phys):
    let (ctrl_attackers, ctrl_wounds, ctrl_brown_left) = run_shrouded(ENEMY_SKELETAL_WARRIORS);
    assert_eq!(ctrl_attackers, vec![ENEMY_SKELETAL_WARRIORS.to_string()]);
    assert_eq!(ctrl_wounds, 2, "Skeletal Warriors (3 Phys) vs Armor 2 deals 2 wounds");
    assert_eq!(ctrl_brown_left, 1);

    // Failing check (top Green token = Orc Summoners, which has Summon -> must draw Brown Gargoyle, 5 Phys):
    let (bug_attackers, bug_wounds, bug_brown_left) = run_shrouded(ENEMY_ORC_SUMMONERS);
    assert_eq!(
        bug_brown_left, 0,
        "Summoned Orc Summoners must recursively draw Brown Gargoyle; active attackers were {bug_attackers:?}, wounds={bug_wounds}, brown_draw remaining={bug_brown_left}"
    );
    assert_eq!(
        bug_wounds, 3,
        "Chained Brown Gargoyle (5 Phys) vs Armor 2 must deal 3 wounds (got {bug_wounds})"
    );
}

#[test]
fn bug_ice_shield_powered_legal_and_reduces_armor_in_ranged_siege() {
    // docs/reference/advanced-actions.md:21 (Ice Shield powered):
    // "Ice Block 3. Reduce the Armor of one enemy blocked this way by 3. Armor cannot be reduced below 1."
    // docs/rules/rulebook.md:676: Blocks only happen in the Block phase — never in RangedSiege or Attack.
    let (mut s, mut u) = setup_solo_combat(321, Hero::Tovak, vec![], &[ENEMY_PROWLERS]);
    s.players[0].hand = vec![
        CardId::from(CARD_ICE_SHIELD),
        CardId::from(CARD_SHIELD_BASH),
    ];
    s.players[0].pure_mana = vec![mana_token(ManaColor::Blue)];
    assert_eq!(s.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

    let legal = enumerate_legal_actions_with_undo(&s, 0, &u);
    // Passing controls in RangedSiege:
    // - Ice Shield BASIC (Ice Block 3) is NOT offered in RangedSiege.
    // - Shield Bash BASIC (Block 3) is NOT offered in RangedSiege.
    assert!(
        !legal.actions.iter().any(|a| matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD)),
        "Control: Ice Shield basic must not be offered in RangedSiege"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_SHIELD_BASH)),
        "Control: Shield Bash basic must not be offered in RangedSiege"
    );

    // Failing check: Ice Shield POWERED IS offered in RangedSiege and immediately strips 3 Armor (3 -> 1)
    // without ever entering Block phase or blocking Prowlers!
    let ice_shield_powered_offered = legal.actions.iter().any(
        |a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD),
    );
    if ice_shield_powered_offered {
        let play_is = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD)
        });
        checked(&mut s, &mut u, &play_is);
        let armor_after = current_enemy_armor(&s, 0);
        panic!(
            "Ice Shield powered was illegally playable in RangedSiege and reduced Prowlers Armor from 3 to {armor_after} without any block"
        );
    }
}

#[test]
fn bug_ice_shield_powered_reduces_armor_of_attack_skipped_enemy_in_block() {
    // docs/reference/advanced-actions.md:21 + FAQ S4 (also cited in closed #147):
    // "Can't block enemies prevented from attacking — No block = no armor reduction."
    //
    // Control (1 variable changed = do NOT cast Whirlwind): Prowlers IS attacking in Block phase,
    // so Ice Shield powered can target it and reduce its Armor 3 -> 1.
    // Failing check (cast Whirlwind on Prowlers so it does NOT attack): Prowlers cannot be blocked,
    // yet Ice Shield powered STILL targets Prowlers and reduces its Armor 3 -> 1!
    let run_ice_shield_block = |skip_with_whirlwind: bool| {
        let (mut s, mut u) = setup_solo_combat(322, Hero::Tovak, vec![], &[ENEMY_PROWLERS]);
        s.players[0].hand = vec![
            CardId::from(CARD_WHIRLWIND),
            CardId::from(CARD_ICE_SHIELD),
        ];
        s.players[0].pure_mana = vec![
            mana_token(ManaColor::White),
            mana_token(ManaColor::Blue),
        ];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);
        if skip_with_whirlwind {
            let cast_ww = find_checked(&s, &u, |a| {
                matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND)
            });
            checked(&mut s, &mut u, &cast_ww);
        }
        let legal = enumerate_legal_actions_with_undo(&s, 0, &u);
        if let Some(play_is) = legal.actions.into_iter().find(
            |a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD),
        ) {
            checked(&mut s, &mut u, &play_is);
        }
        current_enemy_armor(&s, 0)
    };

    // Passing control: attacking Prowlers gets Armor reduced 3 -> 1.
    assert_eq!(run_ice_shield_block(false), 1);

    // Failing check: Whirlwind-skipped Prowlers (cannot be blocked!) must keep Armor 3.
    let skipped_armor = run_ice_shield_block(true);
    assert_eq!(
        skipped_armor, 3,
        "Ice Shield powered illegally reduced Armor of Whirlwind-skipped Prowlers from 3 to {skipped_armor}"
    );
}

#[test]
fn bug_defend_auto_assignment_depends_on_enemy_array_order() {
    // Shades of Tezla Defend rules / FAQ S27 (closed #245):
    // "Only one Defend effect can be applied to a given enemy token. Player chooses which Defend
    //  enemies use their abilities. Unused Defend abilities are lost when the Defend enemy dies."
    //
    // Encounter: Corrupted Priests (Armor 5, Defend 1) + Elven Protectors (Armor 4, Defend 2).
    // With 5 Physical Melee Attack targeting Elven Protectors:
    //   Assigning Corrupted Priests' Defend 1 -> Elven Protectors gives Armor 4 + 1 = 5 (DEFEATED;
    //   its unused Defend 2 is lost, leaving Corrupted Priests at Armor 5 -> total 10 Attack for both).
    // Swapping ONLY combat.enemies array order [Corrupted Priests, Elven Protectors] vs
    //   [Elven Protectors, Corrupted Priests] must NOT change whether 5 Attack defeats Elven Protectors!
    let can_kill_elven_protectors_with_5 = |enemies: &[&str], elven_idx: usize| {
        let (mut s, mut u) = setup_solo_combat(
            323,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            enemies,
        );
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        // Generate 5 Physical Melee Attack via legal card plays: Rage powered (4) + March sideways (1).
        s.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
        s.players[0].pure_mana = vec![mana_token(ManaColor::Red)];
        let play_rage = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE)
        });
        checked(&mut s, &mut u, &play_rage);
        let play_march_sw = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        checked(&mut s, &mut u, &play_march_sw);

        // Select Elven Protectors and confirm target declaration.
        checked(&mut s, &mut u, &A::SubsetSelect { index: elven_idx });
        checked(&mut s, &mut u, &A::SubsetConfirm);
        let legal = enumerate_legal_actions_with_undo(&s, 0, &u);
        legal.actions.contains(&A::ResolveAttack)
    };

    // Passing control: when Corrupted Priests is at index 0, plan_defend assigns Defend 1 -> 5 Attack kills Elven Protectors.
    assert!(
        can_kill_elven_protectors_with_5(&[ENEMY_CORRUPTED_PRIESTS, ENEMY_ELVEN_PROTECTORS], 1),
        "Control: [Corrupted Priests, Elven Protectors] allows killing Elven Protectors with 5 Attack"
    );

    // Failing check (1 variable changed = swap combat.enemies array order):
    // plan_defend forces Elven Protectors (index 0, Defend 2) onto itself (Armor 6), denying the legal 5-Attack kill!
    assert!(
        can_kill_elven_protectors_with_5(&[ENEMY_ELVEN_PROTECTORS, ENEMY_CORRUPTED_PRIESTS], 0),
        "Swapping enemy array order to [Elven Protectors, Corrupted Priests] prevented 5 Attack from killing Elven Protectors (plan_defend hardcoded index 0 Defend +2 instead of letting player choose Corrupted Priests' Defend +1)"
    );
}

#[test]
fn bug_cumbersome_spend_move_locks_to_first_attack_index() {
    // docs/reference/enemy-abilities.md:19, 86:
    // Multi-attack enemy attacks are handled separately; Cumbersome lets the player spend Move
    // points to reduce an attack by 1 per Move point (reduced to 0 = blocked).
    //
    // Symmetric setup: Elemental Priests (Attack 0: 3 Fire, Attack 1: 3 Ice) + Braevalar
    // Nature's Vengeance (-1 on chosen attack, enemy gains Cumbersome) + 2 Move points +
    // matching resistant Mage unit (Armor 4):
    // - Control (Ice Mages + NV on Attack 0 Fire -> 2 Fire): 2 Move zeroes Attack 0 (0 Fire),
    //   Attack 1 (3 Ice) absorbed by Ice Mages (Ice resist, Armor 4) -> 0 Hero wounds, 0 Unit wounds.
    // - Failing check (mirror: Fire Mages + NV on Attack 1 Ice -> 2 Ice): SpendMoveOnCumbersome
    //   has no attack_index and forces both Move points onto Attack 0 (3 Fire -> 1 Fire), leaving
    //   BOTH Attack 0 (1 Fire) and Attack 1 (2 Ice) unblocked -> >= 1 Wound!
    let run_mirror = |unit_id: &str, nv_attack_idx: usize, unit_target_attack_idx: usize| {
        let (mut s, mut u) = setup_solo_combat(
            324,
            Hero::Braevalar,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_ELEMENTAL_PRIESTS],
        );
        s.players[0]
            .skills
            .push(SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE));
        s.players[0].units.push(make_unit(UNIT_INST_0, unit_id, 3));
        s.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);

        // Activate Nature's Vengeance and choose `nv_attack_idx` (-1 on that attack + Cumbersome).
        checked(
            &mut s,
            &mut u,
            &A::UseSkill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
            },
        );
        checked(
            &mut s,
            &mut u,
            &A::ResolveChoice {
                choice_index: nv_attack_idx,
            },
        );

        // Gain 2 Move via March basic.
        let play_march = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        checked(&mut s, &mut u, &play_march);

        // Spend both Move points via SpendMoveOnCumbersome.
        let enemy_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        for _ in 0..2 {
            checked(
                &mut s,
                &mut u,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: enemy_id.clone(),
                },
            );
        }

        // Advance to AssignDamage and assign the intended attack to the resistant Mage unit.
        advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
        checked(
            &mut s,
            &mut u,
            &A::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: unit_target_attack_idx,
                unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
            },
        );
        // Any remaining unassigned attack must go to Hero.
        while let Some(assign_hero) = enumerate_legal_actions_with_undo(&s, 0, &u)
            .actions
            .into_iter()
            .find(|a| matches!(a, A::AssignDamageToHero { .. }))
        {
            checked(&mut s, &mut u, &assign_hero);
        }
        (hand_wounds(&s), s.players[0].units[0].wounded)
    };

    // Passing control: NV on Attack 0 (Fire) + Ice Mages -> 0 Hero wounds, 0 Unit wounds.
    assert_eq!(run_mirror(UNIT_ICE_MAGES, 0, 1), (0, false));

    // Failing check (symmetric mirror: NV on Attack 1 (Ice) + Fire Mages):
    // Forced to spend Move on Attack 0 (Fire) instead of Attack 1 (Ice), inflicting Hero wounds!
    let (hero_w, unit_w) = run_mirror(UNIT_FIRE_MAGES, 1, 0);
    assert_eq!(
        (hero_w, unit_w),
        (0, false),
        "SpendMoveOnCumbersome locked Move reductions to Attack 0 (Fire) instead of allowing Attack 1 (Ice), causing hero_wounds={hero_w}, unit_wounded={unit_w}"
    );
}

#[test]
fn bug_counterattack_ignores_blocked_summoner_attack() {
    // docs/reference/advanced-actions.md:45 (Counterattack):
    // "Attack 2. Get an additional Attack 2 for each enemy blocked this turn."
    // docs/rules/rulebook.md:680 + Compendium FAQ S4 (cited in closed #170):
    // Blocking a Summoner's summoned monster(s) counts as blocking that enemy (1 blocked enemy).
    let run_counterattack_after_blocking = |enemy: &str| {
        let (mut s, mut u) = setup_solo_combat(325, Hero::Tovak, vec![], &[enemy]);
        s.enemy_tokens.brown_draw =
            vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))];
        s.players[0].hand = vec![
            CardId::from(CARD_DETERMINATION),
            CardId::from(CARD_COUNTERATTACK),
        ];
        s.players[0].pure_mana = vec![mana_token(ManaColor::Blue)];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);

        // Determination powered = Block 5 Physical -> blocks Gargoyle (5 Physical).
        let play_det = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
        });
        checked(&mut s, &mut u, &play_det);
        let active_blocker_target = s
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .find(|e| !e.is_summoner_hidden && !e.is_defeated)
            .expect("visible attacking enemy")
            .instance_id
            .clone();
        checked(
            &mut s,
            &mut u,
            &A::DeclareBlock {
                enemy_instance_id: active_blocker_target,
                attack_index: 0,
            },
        );
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        assert!(
            s.combat.as_ref().unwrap().all_damage_blocked_this_phase,
            "All damage was blocked in Block phase"
        );
        let play_ca = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_COUNTERATTACK)
        });
        checked(&mut s, &mut u, &play_ca);
        s.players[0].combat_accumulator.attack.normal
    };

    // Passing control (1 variable changed = Gargoyle directly, not summoned): 2 base + 2 bonus = 4 Attack.
    assert_eq!(run_counterattack_after_blocking(ENEMY_GARGOYLE), 4);

    // Failing check (Orc Summoners summoning Gargoyle): Counterattack yields only 2 instead of 4!
    let summoner_attack = run_counterattack_after_blocking(ENEMY_ORC_SUMMONERS);
    assert_eq!(
        summoner_attack, 4,
        "Counterattack returned {summoner_attack} Attack instead of 4 after blocking Orc Summoners' summoned Gargoyle"
    );
}

#[test]
fn bug_possess_on_summoned_enemy_allows_attacking_its_own_summoner() {
    // docs/reference/spells.md:57 (Possess — Charm powered):
    // "One enemy does not attack. In the Attack phase gain Attack equal to its Attack including
    //  elements (if any) but ignore special abilities. You can target only other enemies with that attack."
    // docs/rules/rulebook.md:680 + Compendium FAQ: The summoned monster stands in for the Summoner;
    // its possessed attack CANNOT target its own returning Summoner!
    let can_kill_self_with_possessed_attack = |enemy: &str| {
        let (mut s, mut u) = setup_solo_combat(326, Hero::Tovak, vec![], &[enemy]);
        s.time_of_day = TimeOfDay::Night;
        s.enemy_tokens.brown_draw =
            vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))];
        s.players[0].hand = vec![CardId::from(CARD_CHARM), CardId::from(CARD_MARCH)];
        s.players[0].pure_mana = vec![
            mana_token(ManaColor::White),
            mana_token(ManaColor::Black),
        ];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);

        // Cast Possess (Charm powered) on the lone visible enemy (Gargoyle, 5 Phys).
        let cast_possess = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CHARM)
        });
        checked(&mut s, &mut u, &cast_possess);

        // Advance to Attack phase: 5 Physical Attack is granted (Orc Summoners Armor = 4; Gargoyle Armor = 4).
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.physical, 5);

        // Declare attack on enemy_0 (the lone enemy in Attack phase) with ZERO other attack cards.
        checked(&mut s, &mut u, &A::SubsetSelect { index: 0 });
        let legal = enumerate_legal_actions_with_undo(&s, 0, &u);
        legal.actions.contains(&A::ResolveAttack)
    };

    // Passing control (1 variable changed = Gargoyle directly): cannot use Gargoyle's possessed 5 Attack against Gargoyle itself.
    assert!(
        !can_kill_self_with_possessed_attack(ENEMY_GARGOYLE),
        "Control: Possess must forbid attacking the possessed Gargoyle itself"
    );

    // Failing check (Orc Summoners summoning Gargoyle): PossessAttackRestriction holds the deleted
    // summoned instance ID instead of Orc Summoners' instance ID, letting the player kill Orc Summoners!
    assert!(
        !can_kill_self_with_possessed_attack(ENEMY_ORC_SUMMONERS),
        "Possess on summoned Gargoyle allowed ResolveAttack to kill its own returning Orc Summoners (Armor 4) with 0 other attack"
    );
}

#[test]
fn bug_disease_in_block_phase_misses_cumbersome_zeroed_enemy() {
    // docs/reference/enemy-abilities.md:19 (Cumbersome):
    // "An attack reduced to 0 is considered successfully blocked."
    // docs/reference/spells.md:20 (Disease):
    // "All enemies blocked during the Block phase get their Armor reduced to 1."
    //
    // Setup: Prowlers (4 Phys, Armor 3) blocked via DeclareBlock + Earth Elemental (4 Phys, Armor 5,
    // Cumbersome) reduced to 0 via 4x SpendMoveOnCumbersome.
    // - Control (1 variable changed = cast Disease in Attack phase): BOTH Prowlers and Earth Elemental -> Armor 1.
    // - Failing check (cast Disease during Block phase, where PlayCardPowered(CARD_CURE) is legal):
    //   Prowlers gets Armor 1, but Earth Elemental stays at Armor 5 because record_zeroed_attacks_as_blocked
    //   only runs at EndCombatPhase!
    let run_disease = |cast_in_block: bool| {
        let (mut s, mut u) = setup_solo_combat(
            327,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            &[ENEMY_PROWLERS, ENEMY_EARTH_ELEMENTAL],
        );
        s.time_of_day = TimeOfDay::Night;
        s.players[0].hand = vec![
            CardId::from(CARD_DETERMINATION),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_CURE),
        ];
        s.players[0].pure_mana = vec![
            mana_token(ManaColor::Blue),
            mana_token(ManaColor::Blue),
            mana_token(ManaColor::Green),
            mana_token(ManaColor::Black),
        ];
        advance_to_phase(&mut s, &mut u, CombatPhase::Block);

        // 1. Block Prowlers (4 Phys) using Determination powered (Block 5).
        let play_det = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
        });
        checked(&mut s, &mut u, &play_det);
        let prowlers_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        checked(
            &mut s,
            &mut u,
            &A::DeclareBlock {
                enemy_instance_id: prowlers_id,
                attack_index: 0,
            },
        );

        // 2. Reduce Earth Elemental (4 Phys, Cumbersome) to 0 using Stamina powered (Move 4).
        let play_stam = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_STAMINA)
        });
        checked(&mut s, &mut u, &play_stam);
        let earth_id = s.combat.as_ref().unwrap().enemies[1].instance_id.clone();
        for _ in 0..4 {
            checked(
                &mut s,
                &mut u,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: earth_id.clone(),
                },
            );
        }

        if cast_in_block {
            let cast_disease = find_checked(&s, &u, |a| {
                matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE)
            });
            checked(&mut s, &mut u, &cast_disease);
            advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        } else {
            advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
            let cast_disease = find_checked(&s, &u, |a| {
                matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE)
            });
            checked(&mut s, &mut u, &cast_disease);
        }

        (current_enemy_armor(&s, 0), current_enemy_armor(&s, 1))
    };

    // Passing control: casting Disease in Attack phase reduces both to Armor 1.
    assert_eq!(run_disease(false), (1, 1));

    // Failing check: casting Disease during Block phase reduces Prowlers (1) but misses Earth Elemental (stays 5)!
    let (prowlers_armor, earth_armor) = run_disease(true);
    assert_eq!(
        (prowlers_armor, earth_armor),
        (1, 1),
        "Disease cast in Block phase reduced Prowlers to {prowlers_armor} but left Cumbersome-zeroed Earth Elemental at Armor {earth_armor} instead of 1"
    );
}
