// Standalone audit experiment for the `combat-order` topic:
// "Does swapping two independently assigned enemy attacks change Wounds or
// consumed unit resistance?"
//
// Tests:
// 1. Clean control: swapping two independently assigned enemy attacks across
//    two different units (ordinary, Poison, Paralyze + OneUnit resistance
//    reindexing) preserves Wounds and consumed unit resistance identically.
// 2. Bug (rulebook.md:729): AssignDamage enumeration and auto-damage hardcode
//    combat.enemies order (unassigned_attacks().next()), preventing the player
//    from choosing which unblocked enemy to process first when order changes
//    Wounds (HeroDamageReduction, IgnoreNextWound + Poison, Rush + Paralyze).
// 3. Bug (spells.md:50): Veil of Mist (WOUND_IMMUNITY_ACTIVE) in PvE zeroes
//    ALL wounds of a multi-wound attack instead of strictly the first Wound.

use mk_data::cards::{
    CARD_FORCE_OF_NATURE, CARD_MARCH, CARD_MIST_FORM, CARD_RUSH_OF_ADRENALINE, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_CURSED_HAGS, ENEMY_DIGGERS, ENEMY_MEDUSA, ENEMY_PROWLERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::faction_tokens::CLOAK_OF_SHIELDING;
use mk_data::scenarios::{first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE};
use mk_data::skills::SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE;
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::{UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST, UNIT_PEASANTS};
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{CombatPhase, Hero, ManaColor, ResistanceElement, TimeOfDay, UnitState},
    ids::{CardId, EnemyTokenId, FactionTokenId, ModifierId, SkillId, UnitId, UnitInstanceId},
    legal_action::LegalAction as A,
    modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource},
    scoring::ExpansionId,
    state::{
        GameState, ManaToken, ManaTokenSource, OwnedFactionToken, PlayerFlags, PlayerUnit,
    },
};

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

fn setup_solo_combat(
    seed: u32,
    hero: Hero,
    expansions: Vec<ExpansionId>,
    enemies: &[&str],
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
    let tokens: Vec<EnemyTokenId> = enemies
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
        .collect();
    execute_enter_combat(
        &mut state,
        0,
        &tokens,
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter combat");
    (state, undo)
}

fn advance_to_assign_damage(state: &mut GameState, undo: &mut UndoStack) {
    // RangedSiege -> Block -> AssignDamage
    if state.combat.as_ref().unwrap().phase == CombatPhase::RangedSiege {
        checked(state, undo, &A::EndCombatPhase);
    }
    if state.combat.as_ref().unwrap().phase == CombatPhase::Block {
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

fn non_wound_hand_count(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .count()
}

#[test]
fn control_independent_unit_assignments_are_order_invariant() {
    // 1. Ordinary attacks: Diggers (3 Physical) -> Guardian Golems (Armor 3, Physical resist),
    //    Prowlers (4 Physical) -> Peasants (Armor 3, no resist) + 1 carryover to Hero.
    let run_ordinary = |enemies: &[&str], targets: &[&str]| {
        let (mut s, mut u) = setup_solo_combat(201, Hero::Tovak, vec![], enemies);
        s.players[0].units.push(make_unit("u_peasants", UNIT_PEASANTS, 1));
        s.players[0].units.push(make_unit("u_golems", UNIT_GUARDIAN_GOLEMS, 2));
        advance_to_assign_damage(&mut s, &mut u);

        for (enemy_index, target_unit) in targets.iter().enumerate() {
            let assign = find_checked(&s, &u, |a| {
                matches!(
                    a,
                    A::AssignDamageToUnit {
                        enemy_index: ei,
                        attack_index: 0,
                        unit_instance_id
                    } if *ei == enemy_index && unit_instance_id.as_str() == *target_unit
                )
            });
            checked(&mut s, &mut u, &assign);
            // If carryover remains (Prowlers 4 - Peasants 3 = 1), assign remainder to Hero.
            if !s.combat.as_ref().unwrap().enemies[enemy_index].damage_assigned {
                checked(
                    &mut s,
                    &mut u,
                    &A::AssignDamageToHero {
                        enemy_index,
                        attack_index: 0,
                    },
                );
            }
        }
        (
            hand_wounds(&s),
            discard_wounds(&s),
            s.players[0]
                .units
                .iter()
                .map(|unit| (unit.instance_id.clone(), unit.wounded, unit.poisoned, unit.used_resistance_this_combat))
                .collect::<Vec<_>>(),
        )
    };
    let ord_ab = run_ordinary(&[ENEMY_DIGGERS, ENEMY_PROWLERS], &["u_golems", "u_peasants"]);
    let ord_ba = run_ordinary(&[ENEMY_PROWLERS, ENEMY_DIGGERS], &["u_peasants", "u_golems"]);
    assert_eq!(ord_ab, ord_ba, "ordinary unit assignments must be order-invariant");
    assert_eq!(ord_ab.0, 1); // 1 carryover wound to Hero
    assert_eq!(ord_ab.2[0].1, true); // Peasants wounded
    assert_eq!(ord_ab.2[1].1, false); // Guardian Golems unwounded
    assert_eq!(ord_ab.2[1].3, true); // Guardian Golems used_resistance_this_combat

    // 2. Poison: Cursed Hags (3 Physical, Poison) -> Guardian Golems (resistant, 0 wounds, NOT poisoned)
    //    vs Diggers (3 Physical) -> Peasants (1 wound, NOT poisoned), reversed.
    let run_poison = |enemies: &[&str], targets: &[&str]| {
        let (mut s, mut u) = setup_solo_combat(202, Hero::Tovak, vec![], enemies);
        s.players[0].units.push(make_unit("u_peasants", UNIT_PEASANTS, 1));
        s.players[0].units.push(make_unit("u_golems", UNIT_GUARDIAN_GOLEMS, 2));
        advance_to_assign_damage(&mut s, &mut u);
        for (enemy_index, target_unit) in targets.iter().enumerate() {
            let assign = find_checked(&s, &u, |a| {
                matches!(
                    a,
                    A::AssignDamageToUnit {
                        enemy_index: ei,
                        attack_index: 0,
                        unit_instance_id
                    } if *ei == enemy_index && unit_instance_id.as_str() == *target_unit
                )
            });
            checked(&mut s, &mut u, &assign);
        }
        (
            hand_wounds(&s),
            discard_wounds(&s),
            s.players[0]
                .units
                .iter()
                .map(|unit| (unit.instance_id.clone(), unit.wounded, unit.poisoned, unit.used_resistance_this_combat))
                .collect::<Vec<_>>(),
        )
    };
    let pois_ab = run_poison(&[ENEMY_CURSED_HAGS, ENEMY_DIGGERS], &["u_golems", "u_peasants"]);
    let pois_ba = run_poison(&[ENEMY_DIGGERS, ENEMY_CURSED_HAGS], &["u_peasants", "u_golems"]);
    assert_eq!(pois_ab, pois_ba, "Poison + resistance unit assignments must be order-invariant");
    assert!(!pois_ab.2[1].2, "Resistant Guardian Golems must not be poisoned when absorbing <= Armor");
    assert!(pois_ab.2[1].3, "Guardian Golems must mark used_resistance_this_combat");

    // 3. Paralyze destroying unit 0 + OneUnit Physical resistance on unit 1:
    //    Medusa (6 Physical, Paralyze) -> u_peasants (index 0, destroyed -> u_herbalist shifts 1 -> 0)
    //    Diggers (3 Physical) -> u_herbalist (index 1, Armor 2, Physical resist -> absorbs 2+2=4, 1 wound, 0 carryover).
    let run_paralyze_shift = |enemies: &[&str], targets: &[&str]| {
        let (mut s, mut u) = setup_solo_combat(203, Hero::Tovak, vec![], enemies);
        s.players[0].units.push(make_unit("u_peasants", UNIT_PEASANTS, 1));
        s.players[0].units.push(make_unit("u_herbalist", UNIT_HERBALIST, 1));
        let pid = s.players[0].id.clone();
        s.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("fon_unit_1"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_FORCE_OF_NATURE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneUnit { unit_index: 1 },
            effect: ModifierEffect::GrantResistances {
                resistances: vec![ResistanceElement::Physical],
            },
            created_at_round: s.round,
            created_by_player_id: pid,
        });

        advance_to_assign_damage(&mut s, &mut u);
        for (enemy_index, target_unit) in targets.iter().enumerate() {
            let assign = find_checked(&s, &u, |a| {
                matches!(
                    a,
                    A::AssignDamageToUnit {
                        enemy_index: ei,
                        attack_index: 0,
                        unit_instance_id
                    } if *ei == enemy_index && unit_instance_id.as_str() == *target_unit
                )
            });
            checked(&mut s, &mut u, &assign);
            if !s.combat.as_ref().unwrap().enemies[enemy_index].damage_assigned {
                checked(
                    &mut s,
                    &mut u,
                    &A::AssignDamageToHero {
                        enemy_index,
                        attack_index: 0,
                    },
                );
            }
        }
        (
            hand_wounds(&s),
            discard_wounds(&s),
            s.players[0]
                .units
                .iter()
                .map(|unit| (unit.instance_id.clone(), unit.wounded, unit.poisoned, unit.used_resistance_this_combat))
                .collect::<Vec<_>>(),
        )
    };
    let para_ab = run_paralyze_shift(&[ENEMY_MEDUSA, ENEMY_DIGGERS], &["u_peasants", "u_herbalist"]);
    let para_ba = run_paralyze_shift(&[ENEMY_DIGGERS, ENEMY_MEDUSA], &["u_herbalist", "u_peasants"]);
    assert_eq!(
        para_ab, para_ba,
        "Paralyze destroying unit 0 must preserve unit 1's OneUnit resistance regardless of order"
    );
    assert_eq!(para_ab.2.len(), 1);
    assert_eq!(para_ab.2[0].0.as_str(), "u_herbalist");
    assert!(para_ab.2[0].3, "u_herbalist must retain OneUnit Physical resistance after u_peasants is destroyed");
}

#[test]
fn bug_assign_damage_forbids_enemy_order_choice_for_damage_reduction() {
    // Rulebook line 729 (Assign Damage §1b): "process all unblocked enemies one by one
    // in whatever order you choose."
    //
    // Level 1 Braevalar (Armor 2) with Elemental Resistance (-1 Physical on next Hero hit)
    // facing Prowlers (4 Physical) + Diggers (3 Physical):
    // - Assigning Diggers (3 - 1 = 2 -> 1 wound) then Prowlers (4 -> 2 wounds) = 3 wounds.
    // - Forced [Prowlers, Diggers] order: Prowlers (4 - 1 = 3 -> 2 wounds) then Diggers (3 -> 2 wounds) = 4 wounds!
    let run_order = |enemies: &[&str], with_unit: bool| {
        let (mut s, mut u) = setup_solo_combat(
            210,
            Hero::Braevalar,
            vec![ExpansionId::ShadesOfTezla],
            enemies,
        );
        s.players[0]
            .skills
            .push(SkillId::from(SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE));
        if with_unit {
            s.players[0].units.push(make_unit("u_peasants", UNIT_PEASANTS, 1));
        }

        // Activate Elemental Resistance and pick option 1 (-1 Physical / ColdFire).
        checked(
            &mut s,
            &mut u,
            &A::UseSkill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE),
            },
        );
        checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 1 });

        advance_to_assign_damage(&mut s, &mut u);
        (s, u)
    };

    // Passing control: when Diggers happens to be at index 0, auto-damage gives 3 wounds.
    let (s_good, _) = run_order(&[ENEMY_DIGGERS, ENEMY_PROWLERS], false);
    assert_eq!(hand_wounds(&s_good), 3, "Diggers first with -1 Physical yields 3 wounds");

    // Failing check A (interactive AssignDamage): even with a unit keeping AssignDamage interactive,
    // player cannot choose enemy_index 1 (Diggers) before enemy_index 0 (Prowlers).
    let (s_interactive, u_interactive) = run_order(&[ENEMY_PROWLERS, ENEMY_DIGGERS], true);
    let legal = enumerate_legal_actions_with_undo(&s_interactive, 0, &u_interactive);
    let can_assign_enemy_1_first = legal.actions.iter().any(|a| {
        matches!(
            a,
            A::AssignDamageToHero {
                enemy_index: 1,
                attack_index: 0
            }
        )
    });
    assert!(
        can_assign_enemy_1_first,
        "Rulebook line 729 allows processing enemy_index 1 (Diggers) before enemy_index 0 (Prowlers), but legal menu only offered: {:?}",
        legal.actions
    );
}

#[test]
fn bug_assign_damage_forbids_enemy_order_choice_for_poison_with_cloak() {
    // Armor 3 Hero with Cloak of Shielding (IgnoreNextWound) facing Diggers (3 Physical)
    // and Cursed Hags (3 Physical, Poison):
    // - Processing Cursed Hags first: Cloak ignores the 1 wound + Poison discard wound (0+0),
    //   then Diggers deals 1 ordinary wound -> 1 total wound (0 discard wounds).
    // - Forced [Diggers, Cursed Hags] order: Diggers burns Cloak, then Cursed Hags deals
    //   1 hand wound + 1 Poison discard wound -> 2 total wounds!
    let run_order = |enemies: &[&str]| {
        let (mut s, mut u) = setup_solo_combat(
            211,
            Hero::Tovak,
            vec![ExpansionId::ShadesOfTezla],
            enemies,
        );
        s.players[0].armor = 3;
        s.players[0].faction_tokens.push(OwnedFactionToken {
            token_id: FactionTokenId::from(CLOAK_OF_SHIELDING),
            acquired_this_turn: false,
        });
        checked(
            &mut s,
            &mut u,
            &A::UseFactionToken {
                token_id: FactionTokenId::from(CLOAK_OF_SHIELDING),
            },
        );
        advance_to_assign_damage(&mut s, &mut u);
        s
    };

    // Passing control: when Cursed Hags is at index 0, Cloak prevents Poison -> 1 hand, 0 discard.
    let s_hags_first = run_order(&[ENEMY_CURSED_HAGS, ENEMY_DIGGERS]);
    assert_eq!(hand_wounds(&s_hags_first), 1);
    assert_eq!(discard_wounds(&s_hags_first), 0);

    // Failing check: when Diggers is at index 0, auto-damage skips AssignDamage without letting
    // the player assign Cursed Hags first, inflicting an extra Poison discard wound.
    let s_diggers_first = run_order(&[ENEMY_DIGGERS, ENEMY_CURSED_HAGS]);
    assert_eq!(
        discard_wounds(&s_diggers_first),
        0,
        "Auto-damage forced Diggers (index 0) to waste Cloak of Shielding before Cursed Hags (index 1), inflicting {} extra Poison discard wound(s) (phase={:?})",
        discard_wounds(&s_diggers_first),
        s_diggers_first.combat.as_ref().map(|c| c.phase)
    );
}

#[test]
fn bug_assign_damage_forbids_enemy_order_choice_for_rush_and_paralyze() {
    // Armor 3 Hero (Hand limit 5 -> no Knockout from 3 total wounds) with Rush of Adrenaline (Basic),
    // 0 units (auto-damage path where Paralyze discards immediately — distinct from #1643):
    // - [Medusa (6 Physical Paralyze = 2 wounds), Diggers (3 Physical = 1 wound)]:
    //   Medusa discards initial hand, Rush draws 2, Diggers adds 1 wound and Rush draws 1 -> 3 cards kept.
    // - [Diggers, Medusa]:
    //   Diggers triggers Rush draw (+1 card), then Medusa discards that freshly drawn card,
    //   leaving only 2 non-Wound cards in hand!
    let run_order = |enemies: &[&str]| {
        let mut s = create_solo_game(212, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        s.players[0].armor = 3;
        s.players[0].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE), CardId::from(CARD_MARCH)];
        s.players[0].deck = vec![CardId::from(CARD_MARCH); 5];
        // Play Rush of Adrenaline (Basic) before entering combat (Turn-duration modifier).
        let play_rush = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RUSH_OF_ADRENALINE)
        });
        checked(&mut s, &mut u, &play_rush);

        let tokens: Vec<EnemyTokenId> = enemies
            .iter()
            .enumerate()
            .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
            .collect();
        execute_enter_combat(&mut s, 0, &tokens, false, None, EnterCombatOptions::default())
            .expect("enter combat");
        advance_to_assign_damage(&mut s, &mut u);
        s
    };

    // Passing control: Medusa first -> 3 non-Wound cards drawn by Rush survive Paralyze.
    let s_medusa_first = run_order(&[ENEMY_MEDUSA, ENEMY_DIGGERS]);
    assert_eq!(hand_wounds(&s_medusa_first), 3);
    assert_eq!(non_wound_hand_count(&s_medusa_first), 3);

    // Failing check: Diggers first -> forced order destroys the Rush draw from Diggers.
    let s_diggers_first = run_order(&[ENEMY_DIGGERS, ENEMY_MEDUSA]);
    assert_eq!(
        non_wound_hand_count(&s_diggers_first),
        3,
        "Forced [Diggers, Medusa] order lost a Rush of Adrenaline drawn card (kept {}, expected 3 when player may process Medusa first)",
        non_wound_hand_count(&s_diggers_first)
    );
}

#[test]
fn bug_veil_of_mist_pve_ignores_all_wounds_of_multi_wound_attack() {
    // docs/reference/spells.md:50 (Veil of Mist — Mist Form powered):
    // "Your hero ignores the first Wound from enemies this turn. Also ignore any
    //  additional effects of that wound."
    //
    // Control: 1-wound Poison attack (Cursed Hags 3 dmg vs Armor 3) -> 0 hand, 0 discard wounds.
    let cast_veil_of_mist_and_take = |armor: u32, enemy: &str| {
        let mut s = create_solo_game(213, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        checked(
            &mut s,
            &mut u,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        s.time_of_day = TimeOfDay::Night;
        s.source.dice.clear();
        s.players[0].armor = armor;
        s.players[0].hand = vec![CardId::from(CARD_MIST_FORM), CardId::from(CARD_MARCH)];
        s.players[0].pure_mana = vec![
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
        ];
        let token = EnemyTokenId::from(format_enemy_token_id(enemy, 1));
        execute_enter_combat(&mut s, 0, &[token], false, None, EnterCombatOptions::default())
            .unwrap();

        let cast_veil = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MIST_FORM)
        });
        checked(&mut s, &mut u, &cast_veil);
        assert!(s.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));

        advance_to_assign_damage(&mut s, &mut u);
        s
    };

    // Passing control: 1-wound Poison attack -> 0 hand wounds, 0 discard wounds, immunity consumed.
    let s_one_wound = cast_veil_of_mist_and_take(3, ENEMY_CURSED_HAGS);
    assert_eq!(hand_wounds(&s_one_wound), 0);
    assert_eq!(discard_wounds(&s_one_wound), 0);
    assert!(!s_one_wound.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));

    // Failing check: 2-wound attack (Prowlers 4 dmg vs Armor 2 = 2 raw wounds).
    // Ignoring ONLY the first Wound leaves 1 Wound taken!
    let s_two_wounds = cast_veil_of_mist_and_take(2, ENEMY_PROWLERS);
    assert_eq!(
        hand_wounds(&s_two_wounds),
        1,
        "Veil of Mist ignored ALL {} wounds of a 2-wound Prowlers attack vs Armor 2 (got {} hand wounds, expected 1)",
        2,
        hand_wounds(&s_two_wounds)
    );
}
