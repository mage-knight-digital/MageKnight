//! Integration tests for casting *Disease* (*Cure* powered) during `CombatPhase::Block`
//! against enemies whose attacks have been reduced to 0 (via Cumbersome, Dodge and Weave,
//! or other attack reductions) before `record_zeroed_attacks_as_blocked` runs at phase exit.

use std::collections::BTreeMap;

use mk_data::cards::{
    CARD_BANNER_OF_FEAR, CARD_BURNING_SHIELD, CARD_CURE, CARD_DODGE_AND_WEAVE,
    CARD_KRANG_SAVAGE_HARVESTING, CARD_MARCH, CARD_STAMINA, CARD_SWIFTNESS, CARD_WHIRLWIND,
    CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_EARTH_ELEMENTAL, ENEMY_MEDUSA, ENEMY_PROWLERS, ENEMY_SHADOW, ENEMY_ZOMBIE_HORDE,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{apply_higher_level_variant, solo_conquest, SCENARIO_SOLO_CONQUEST};
use mk_data::skills::{SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_KRANG_SHAMANIC_RITUAL};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::UNIT_PEASANTS;
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::execute_enter_combat,
    combat_resolution::{effective_enemy_armor, enemy_definition},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{
        create_solo_game, create_solo_game_with_scenario, create_two_player_game,
        place_initial_tiles,
    },
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{
        BasicManaColor, CombatContext, CombatPhase, Hero, ManaColor, RoundPhase, SidewaysAs,
        TimeOfDay, UnitState,
    },
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, SkillId, UnitId, UnitInstanceId},
    legal_action::{HigherLevelDraftAction, LegalAction as A},
    modifier::{EnemyStat as ModEnemyStat, ModifierEffect},
    pending::{ActivePending, LevelUpRewardPhase},
    scoring::ExpansionId,
    state::{BannerAttachment, GameState, ManaToken, ManaTokenSource, PlayerUnit},
};

const UNIT_INST_0: &str = "unit_0";

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let ep = state.action_epoch;
    apply_checked_action(state, undo, 0, action, ep)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    legal.actions.into_iter().find(pred).unwrap_or_else(|| {
        let all = enumerate_legal_actions_with_undo(state, 0, undo).actions;
        panic!("expected matching legal action; available: {all:?}");
    })
}

fn resolve_first_choice_while_pending(state: &mut GameState, undo: &mut UndoStack) {
    while state.players[0].pending.active.is_some() {
        let act = find_checked(state, undo, |a| matches!(a, A::ResolveChoice { .. }));
        checked(state, undo, &act);
    }
}

fn enemy_armor_for_player(state: &GameState, player_idx: usize, enemy_idx: usize) -> u32 {
    let combat = state.combat.as_ref().expect("in combat");
    let enemy = &combat.enemies[enemy_idx];
    let def = enemy_definition(enemy).expect("enemy def");
    effective_enemy_armor(
        combat,
        enemy,
        def,
        &state.active_modifiers,
        &state.players[player_idx].id,
        0,
    )
}

fn current_enemy_armor(state: &GameState, enemy_idx: usize) -> u32 {
    enemy_armor_for_player(state, 0, enemy_idx)
}

fn count_disease_armor_modifiers(state: &GameState) -> usize {
    state
        .active_modifiers
        .iter()
        .filter(|m| {
            matches!(
                &m.effect,
                ModifierEffect::EnemyStat {
                    stat: ModEnemyStat::Armor,
                    amount: -100,
                    minimum: 1,
                    ..
                }
            )
        })
        .count()
}

fn hand_wound_count(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn advance_to_phase(state: &mut GameState, undo: &mut UndoStack, target: CombatPhase) {
    while let Some(phase) = state.combat.as_ref().map(|c| c.phase) {
        if phase == target {
            break;
        }
        checked(state, undo, &A::EndCombatPhase);
    }
}

fn give_mana(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn give_disease_mana(state: &mut GameState) {
    give_mana(state, ManaColor::Green);
    give_mana(state, ManaColor::Black);
}

fn cast_disease(state: &mut GameState, undo: &mut UndoStack) {
    let act = find_checked(state, undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE)
    });
    checked(state, undo, &act);
    resolve_first_choice_while_pending(state, undo);
}

fn setup_block_combat(
    hero: Hero,
    enemy_ids: &[&str],
    hand: &[&str],
) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, hero);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;
    state.source.dice.clear();
    state.players[0].hand = hand.iter().map(|&c| CardId::from(c)).collect();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.players[0].move_points = 0;

    let tokens: Vec<EnemyTokenId> = enemy_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| EnemyTokenId::from(format_enemy_token_id(id, (i as u32) + 1)))
        .collect();
    execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .expect("enter combat");
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    (state, UndoStack::new())
}

fn move_to_hex(s: &mut GameState, u: &mut UndoStack, target: HexCoord, keep_cards: &[&str]) {
    for _ in 0..25 {
        let pos = s.players[0].position.expect("player position");
        let dist = pos.distance(target);
        if dist == 0 {
            return;
        }
        let actions = enumerate_legal_actions_with_undo(s, 0, u).actions;
        if let Some(m) = actions
            .iter()
            .filter(|a| matches!(a, A::Move { .. }))
            .min_by_key(|a| match a {
                A::Move { target: t, .. } => t.distance(target),
                _ => 999,
            })
            .cloned()
        {
            if let A::Move { target: t, .. } = m {
                if t.distance(target) < dist {
                    checked(s, u, &m);
                    continue;
                }
            }
        }
        let move_card = actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    A::PlayCardBasic { card_id, .. }
                        if matches!(
                            card_id.as_str(),
                            CARD_MARCH
                                | CARD_STAMINA
                                | CARD_SWIFTNESS
                                | CARD_KRANG_SAVAGE_HARVESTING
                        ) && !keep_cards.contains(&card_id.as_str())
                )
            })
            .cloned()
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| {
                        matches!(
                            a,
                            A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. }
                                if !keep_cards.contains(&card_id.as_str())
                        )
                    })
                    .cloned()
            })
            .expect("expected legal Move card to reach target hex");
        checked(s, u, &move_card);
    }
    panic!("failed to reach {target:?} within 25 steps");
}

fn use_shamanic_ritual_black(s: &mut GameState, u: &mut UndoStack) {
    let sr = find_checked(s, u, |a| {
        matches!(a, A::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_SHAMANIC_RITUAL)
    });
    checked(s, u, &sr);
    while s.players[0].pending.active.is_some() {
        let opt = match &s.players[0].pending.active {
            Some(ActivePending::Choice(ch)) => ch
                .options
                .iter()
                .position(|o| matches!(o, CardEffect::GainMana { color: ManaColor::Black, .. }))
                .expect("Black mana option from Shamanic Ritual"),
            other => panic!("unexpected pending after Shamanic Ritual: {other:?}"),
        };
        checked(s, u, &A::ResolveChoice { choice_index: opt });
    }
}

fn run_from_setup_dungeon_cumbersome_disease(cast_in_block: bool) -> (u32, u32) {
    let mut cfg = solo_conquest();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    apply_higher_level_variant(&mut cfg, 6, None).unwrap();
    let mut s = create_solo_game_with_scenario(5183, Hero::Krang, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    while let Some(ActivePending::LevelUpReward(r)) = &s.players[0].pending.active {
        if r.phase != LevelUpRewardPhase::SelectSkill {
            break;
        }
        let idx = r
            .drawn_skills
            .iter()
            .position(|sk| sk.as_str() == SKILL_KRANG_SHAMANIC_RITUAL)
            .unwrap_or(0);
        checked(
            &mut s,
            &mut u,
            &A::ChooseLevelUpSkill {
                skill_index: idx,
                from_common_pool: false,
            },
        );
    }
    let cure_idx = match &s.players[0].pending.active {
        Some(ActivePending::HigherLevelDraft(d)) => d
            .drawn_spells
            .iter()
            .position(|c| c.as_str() == CARD_CURE)
            .expect("Cure in draft"),
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    };
    for _ in 0..2 {
        checked(
            &mut s,
            &mut u,
            &A::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
            },
        );
    }
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuySpell {
                index: cure_idx,
                use_crystal: false,
            },
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::Green,
            },
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::Blue,
            },
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    let dungeon = HexCoord::new(1, -2);
    move_to_hex(&mut s, &mut u, dungeon, &[CARD_CURE, CARD_STAMINA, CARD_MARCH]);
    checked(&mut s, &mut u, &A::EnterSite);
    assert_eq!(
        s.combat.as_ref().unwrap().enemies[0].enemy_id.as_str(),
        ENEMY_EARTH_ELEMENTAL
    );
    advance_to_phase(&mut s, &mut u, CombatPhase::Block);
    for _ in 0..6 {
        if s.players[0].move_points >= 4 {
            break;
        }
        let acts = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        let mv = acts
            .iter()
            .find(|a| {
                matches!(
                    a,
                    A::PlayCardPowered { card_id, .. }
                        if matches!(card_id.as_str(), CARD_STAMINA | CARD_MARCH)
                )
            })
            .or_else(|| {
                acts.iter().find(|a| {
                    matches!(
                        a,
                        A::PlayCardBasic { card_id, .. }
                            if matches!(
                                card_id.as_str(),
                                CARD_STAMINA | CARD_MARCH | CARD_SWIFTNESS | CARD_KRANG_SAVAGE_HARVESTING
                            )
                    )
                })
            })
            .or_else(|| {
                acts.iter().find(|a| {
                    matches!(
                        a,
                        A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. }
                            if card_id.as_str() != CARD_CURE
                    )
                })
            })
            .cloned()
            .expect("expected legal Move card for Cumbersome");
        checked(&mut s, &mut u, &mv);
        resolve_first_choice_while_pending(&mut s, &mut u);
    }
    let earth_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    for _ in 0..4 {
        checked(
            &mut s,
            &mut u,
            &A::SpendMoveOnCumbersome {
                enemy_instance_id: earth_id.clone(),
            },
        );
    }
    use_shamanic_ritual_black(&mut s, &mut u);

    if cast_in_block {
        cast_disease(&mut s, &mut u);
        let block_armor = current_enemy_armor(&s, 0);
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        (block_armor, current_enemy_armor(&s, 0))
    } else {
        let block_armor = current_enemy_armor(&s, 0);
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        cast_disease(&mut s, &mut u);
        (block_armor, current_enemy_armor(&s, 0))
    }
}

#[test]
fn disease_in_block_phase_reduces_cumbersome_zeroed_enemy_from_setup() {
    let (block_armor, attack_armor) = run_from_setup_dungeon_cumbersome_disease(true);
    assert_eq!(
        block_armor, 1,
        "Disease cast in Block phase must immediately reduce Cumbersome-zeroed Earth Elemental Armor to 1"
    );
    assert_eq!(
        attack_armor, 1,
        "Block-phase Disease must keep Cumbersome-zeroed Earth Elemental at Armor 1 in Attack phase"
    );
}

#[test]
fn control_disease_in_attack_phase_reduces_cumbersome_zeroed_enemy_from_setup() {
    let (block_armor, attack_armor) = run_from_setup_dungeon_cumbersome_disease(false);
    assert_eq!(
        block_armor, 5,
        "Before Disease is cast, Earth Elemental retains base Armor 5"
    );
    assert_eq!(
        attack_armor, 1,
        "Control: Attack-phase Disease reduces Cumbersome-zeroed Earth Elemental Armor 5 -> 1"
    );
}

#[test]
fn disease_in_block_phase_skips_partial_cumbersome_and_unblocked_paralyze_enemy() {
    // 1. Partial Cumbersome reduction (3 of 4 Move -> remaining attack 1 > 0) keeps full Armor 5.
    {
        let (mut state, mut undo) =
            setup_block_combat(Hero::Tovak, &[ENEMY_EARTH_ELEMENTAL], &[CARD_CURE]);
        state.players[0].move_points = 3;
        give_disease_mana(&mut state);

        let earth_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        for _ in 0..3 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: earth_id.clone(),
                },
            );
        }

        cast_disease(&mut state, &mut undo);
        assert_eq!(count_disease_armor_modifiers(&state), 0);
        assert_eq!(
            current_enemy_armor(&state, 0),
            5,
            "Partially reduced Cumbersome enemy (attack > 0) must keep full Armor 5"
        );
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 1, "1 remaining damage deals 1 wound to Armor-2 hero");
        assert_eq!(current_enemy_armor(&state, 0), 5);
    }

    // 2. Authentic Paralyze line: zero Earth Elemental with 4 Move, leave Medusa (Paralyze)
    //    unblocked, and cast Disease in Block before Medusa wipes remaining non-wound cards.
    {
        let (mut state, mut undo) = setup_block_combat(
            Hero::Tovak,
            &[ENEMY_EARTH_ELEMENTAL, ENEMY_MEDUSA],
            &[CARD_CURE, CARD_MARCH],
        );
        state.players[0].move_points = 4;
        give_disease_mana(&mut state);

        let earth_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        for _ in 0..4 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: earth_id.clone(),
                },
            );
        }

        cast_disease(&mut state, &mut undo);
        assert_eq!(current_enemy_armor(&state, 0), 1);
        assert_eq!(current_enemy_armor(&state, 1), 4);

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        // Medusa (6 Phys vs Hero Armor 2) deals 3 wounds and Paralyze discards March.
        assert_eq!(
            state.players[0].hand,
            vec![CardId::from(CARD_WOUND); 3],
            "Unblocked Medusa must deal 3 wounds and Paralyze must discard March from hand"
        );
        assert!(
            state.players[0]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_MARCH),
            "Paralyze must move March into discard pile"
        );
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert!(!state.combat.as_ref().unwrap().enemies[1].is_blocked);
        assert_eq!(
            current_enemy_armor(&state, 0),
            1,
            "Earth Elemental zeroed before Block-phase Disease stays at Armor 1 in Attack"
        );
        assert_eq!(
            current_enemy_armor(&state, 1),
            4,
            "Unblocked Medusa must keep full Armor 4"
        );
    }
}

#[test]
fn disease_in_block_phase_ignores_whirlwind_skipped_enemy() {
    // 1. Whirlwind-skipped Earth Elemental (no Move spent) is NOT blocked -> keeps Armor 5.
    {
        let (mut state, mut undo) = setup_block_combat(
            Hero::Tovak,
            &[ENEMY_EARTH_ELEMENTAL],
            &[CARD_WHIRLWIND, CARD_CURE],
        );
        give_mana(&mut state, ManaColor::White);
        give_disease_mana(&mut state);

        let cast_whirlwind = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND)
        });
        checked(&mut state, &mut undo, &cast_whirlwind);
        resolve_first_choice_while_pending(&mut state, &mut undo);

        cast_disease(&mut state, &mut undo);
        assert_eq!(count_disease_armor_modifiers(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 5);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 5);
    }

    // 2. Even after zeroing Earth Elemental with Cumbersome, skipping its attack with Whirlwind
    //    before Disease matches record_zeroed_attacks_as_blocked (FAQ S4: skipped != blocked).
    {
        let (mut state, mut undo) = setup_block_combat(
            Hero::Tovak,
            &[ENEMY_EARTH_ELEMENTAL],
            &[CARD_WHIRLWIND, CARD_CURE],
        );
        state.players[0].move_points = 4;
        give_mana(&mut state, ManaColor::White);
        give_disease_mana(&mut state);

        let earth_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        for _ in 0..4 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: earth_id.clone(),
                },
            );
        }

        let cast_whirlwind = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND)
        });
        checked(&mut state, &mut undo, &cast_whirlwind);
        resolve_first_choice_while_pending(&mut state, &mut undo);

        cast_disease(&mut state, &mut undo);
        assert_eq!(count_disease_armor_modifiers(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 5);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 5);
    }
}

#[test]
fn disease_in_block_phase_multi_attack_cumbersome_partial_full_mixed_and_banner_cancelled() {
    // Zombie Horde: 3×1 Physical attacks, Cumbersome, Armor 5.

    // 1. Partial Cumbersome (2 of 3 attacks zeroed) -> keeps full Armor 5.
    {
        let (mut state, mut undo) =
            setup_block_combat(Hero::Tovak, &[ENEMY_ZOMBIE_HORDE], &[CARD_CURE]);
        state.players[0].move_points = 2;
        give_disease_mana(&mut state);
        let zombie_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        for _ in 0..2 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: zombie_id.clone(),
                },
            );
        }
        cast_disease(&mut state, &mut undo);
        assert_eq!(count_disease_armor_modifiers(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 5);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 1);
        assert_eq!(current_enemy_armor(&state, 0), 5);
    }

    // 2. Full Cumbersome (all 3 attacks zeroed) -> Armor drops 5 -> 1.
    {
        let (mut state, mut undo) =
            setup_block_combat(Hero::Tovak, &[ENEMY_ZOMBIE_HORDE], &[CARD_CURE]);
        state.players[0].move_points = 3;
        give_disease_mana(&mut state);
        let zombie_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        for _ in 0..3 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: zombie_id.clone(),
                },
            );
        }
        cast_disease(&mut state, &mut undo);
        assert_eq!(current_enemy_armor(&state, 0), 1);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 1);
    }

    // 3. Mixed: DeclareBlock on attack 0 + 2× SpendMoveOnCumbersome on attacks 1 & 2 -> Armor 1.
    {
        let (mut state, mut undo) =
            setup_block_combat(Hero::Tovak, &[ENEMY_ZOMBIE_HORDE], &[CARD_CURE]);
        state.players[0].combat_accumulator.block = 1;
        state.players[0].combat_accumulator.block_elements.physical = 1;
        state.players[0].move_points = 2;
        give_disease_mana(&mut state);

        let zombie_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        checked(
            &mut state,
            &mut undo,
            &A::DeclareBlock {
                enemy_instance_id: zombie_id.clone(),
                attack_index: 0,
            },
        );
        for _ in 0..2 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: zombie_id.clone(),
                },
            );
        }
        assert!(
            !state.combat.as_ref().unwrap().enemies[0].is_blocked,
            "is_blocked is not yet materialized before EndCombatPhase"
        );
        cast_disease(&mut state, &mut undo);
        assert_eq!(current_enemy_armor(&state, 0), 1);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 1);
    }

    // 4. Banner of Fear cancels attack 0 + 2× SpendMoveOnCumbersome zeroes attacks 1 & 2 ->
    //    cancelled attack is NOT blocked (FAQ S4), so Disease leaves Armor 5.
    {
        let (mut state, mut undo) =
            setup_block_combat(Hero::Tovak, &[ENEMY_ZOMBIE_HORDE], &[CARD_CURE]);
        let unit_iid = UnitInstanceId::from(UNIT_INST_0);
        state.players[0].units.push(PlayerUnit {
            instance_id: unit_iid.clone(),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FEAR),
            unit_instance_id: unit_iid.clone(),
            is_used_this_round: false,
        });
        state.players[0].move_points = 2;
        give_disease_mana(&mut state);

        let zombie_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        checked(
            &mut state,
            &mut undo,
            &A::UseBannerFear {
                unit_instance_id: unit_iid,
                enemy_instance_id: zombie_id.clone(),
                attack_index: 0,
            },
        );
        for _ in 0..2 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: zombie_id.clone(),
                },
            );
        }

        cast_disease(&mut state, &mut undo);
        assert_eq!(count_disease_armor_modifiers(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 5);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 5);
    }
}

#[test]
fn disease_in_block_phase_applies_to_dodge_and_weave_zeroed_enemy_not_partial() {
    // 1. Powered Dodge and Weave (-4 on Prowlers Attack 4 -> 0) + Block-phase Disease -> Armor 1.
    {
        let (mut state, mut undo) = setup_block_combat(
            Hero::Tovak,
            &[ENEMY_PROWLERS],
            &[CARD_DODGE_AND_WEAVE, CARD_CURE],
        );
        give_mana(&mut state, ManaColor::White);
        give_disease_mana(&mut state);

        let play_dw = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE)
        });
        checked(&mut state, &mut undo, &play_dw);
        resolve_first_choice_while_pending(&mut state, &mut undo);

        cast_disease(&mut state, &mut undo);
        assert_eq!(current_enemy_armor(&state, 0), 1);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 1);
    }

    // 2. Matched control: Basic Dodge and Weave (-2 on Prowlers Attack 4 -> 2 > 0) -> Armor 3.
    {
        let (mut state, mut undo) = setup_block_combat(
            Hero::Tovak,
            &[ENEMY_PROWLERS],
            &[CARD_DODGE_AND_WEAVE, CARD_CURE],
        );
        give_disease_mana(&mut state);

        let play_dw = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE)
        });
        checked(&mut state, &mut undo, &play_dw);
        resolve_first_choice_while_pending(&mut state, &mut undo);

        cast_disease(&mut state, &mut undo);
        assert_eq!(count_disease_armor_modifiers(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 3);
        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(hand_wound_count(&state), 1);
        assert_eq!(current_enemy_armor(&state, 0), 3);
    }
}

#[test]
fn disease_in_block_phase_respects_arcane_immunity_on_zeroed_shadow() {
    // Shadow: Attack 4 ColdFire, Elusive (Armor 8 unblocked / 4 blocked), Arcane Immunity.

    // 1. Braevalar's Nature's Vengeance (-1 + Cumbersome) + 3× SpendMoveOnCumbersome -> attack 0.
    {
        let (mut state, mut undo) =
            setup_block_combat(Hero::Braevalar, &[ENEMY_SHADOW], &[CARD_CURE]);
        state.players[0]
            .skills
            .push(SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE));
        state.players[0].move_points = 3;
        give_disease_mana(&mut state);

        let nv = find_checked(&state, &undo, |a| {
            matches!(a, A::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE)
        });
        checked(&mut state, &mut undo, &nv);
        resolve_first_choice_while_pending(&mut state, &mut undo);

        let shadow_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        for _ in 0..3 {
            checked(
                &mut state,
                &mut undo,
                &A::SpendMoveOnCumbersome {
                    enemy_instance_id: shadow_id.clone(),
                },
            );
        }

        cast_disease(&mut state, &mut undo);
        assert_eq!(
            count_disease_armor_modifiers(&state),
            0,
            "Disease must not push armor modifiers onto Arcane Immune Shadow"
        );
        assert_eq!(current_enemy_armor(&state, 0), 8);

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(
            current_enemy_armor(&state, 0),
            4,
            "Zeroed Shadow drops only to Elusive Armor 4, never Disease Armor 1"
        );
    }

    // 2. Powered Dodge and Weave (-4 -> 0) on Arcane Immune Shadow -> Disease has no effect.
    {
        let (mut state, mut undo) = setup_block_combat(
            Hero::Tovak,
            &[ENEMY_SHADOW],
            &[CARD_DODGE_AND_WEAVE, CARD_CURE],
        );
        give_mana(&mut state, ManaColor::White);
        give_disease_mana(&mut state);

        let play_dw = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE)
        });
        checked(&mut state, &mut undo, &play_dw);
        resolve_first_choice_while_pending(&mut state, &mut undo);

        cast_disease(&mut state, &mut undo);
        assert_eq!(count_disease_armor_modifiers(&state), 0);
        assert_eq!(current_enemy_armor(&state, 0), 8);

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
        assert_eq!(current_enemy_armor(&state, 0), 4);
    }
}

#[test]
fn disease_in_block_phase_preserves_burning_shield_declare_block_on_cumbersome_zeroed_enemy() {
    let (mut state, mut undo) = setup_block_combat(
        Hero::Tovak,
        &[ENEMY_EARTH_ELEMENTAL],
        &[CARD_CURE, CARD_BURNING_SHIELD],
    );
    state.players[0].move_points = 4;
    give_disease_mana(&mut state);
    give_mana(&mut state, ManaColor::Red);

    let earth_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    for _ in 0..4 {
        checked(
            &mut state,
            &mut undo,
            &A::SpendMoveOnCumbersome {
                enemy_instance_id: earth_id.clone(),
            },
        );
    }

    cast_disease(&mut state, &mut undo);
    assert_eq!(current_enemy_armor(&state, 0), 1);

    // Zeroed attack remains declarable with Burning Shield during Block phase.
    let play_bs = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_BURNING_SHIELD)
    });
    checked(&mut state, &mut undo, &play_bs);
    checked(
        &mut state,
        &mut undo,
        &A::DeclareBlock {
            enemy_instance_id: earth_id,
            attack_index: 0,
        },
    );
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .fire,
        4,
        "Burning Shield must still trigger Fire Attack 4 on a Cumbersome-zeroed enemy after Disease"
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(current_enemy_armor(&state, 0), 1);
}

#[test]
fn disease_in_block_phase_on_cumbersome_zeroed_enemy_undo_round_trip() {
    let (mut state, mut undo) =
        setup_block_combat(Hero::Tovak, &[ENEMY_EARTH_ELEMENTAL], &[CARD_CURE]);
    state.players[0].move_points = 4;
    give_disease_mana(&mut state);

    let earth_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    for _ in 0..4 {
        checked(
            &mut state,
            &mut undo,
            &A::SpendMoveOnCumbersome {
                enemy_instance_id: earth_id.clone(),
            },
        );
    }

    assert_eq!(current_enemy_armor(&state, 0), 5);
    let mana_before = state.players[0].pure_mana.len();

    cast_disease(&mut state, &mut undo);
    assert_eq!(current_enemy_armor(&state, 0), 1);
    assert_eq!(count_disease_armor_modifiers(&state), 1);
    assert!(state.players[0].hand.is_empty());

    // Undo restores Cure, mana, and Earth Elemental Armor 5.
    checked(&mut state, &mut undo, &A::Undo);
    assert_eq!(current_enemy_armor(&state, 0), 5);
    assert_eq!(count_disease_armor_modifiers(&state), 0);
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_CURE)]);
    assert_eq!(state.players[0].pure_mana.len(), mana_before);

    // Re-casting Disease after Undo reapplies Armor 1 cleanly into Attack phase.
    cast_disease(&mut state, &mut undo);
    assert_eq!(current_enemy_armor(&state, 0), 1);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(current_enemy_armor(&state, 0), 1);
}

#[test]
fn disease_in_block_phase_cooperative_assault_scopes_to_acting_players_cumbersome_enemy() {
    let mut state = create_two_player_game(42, Hero::Tovak, Hero::Goldyx);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_CURE)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.players[0].move_points = 4;
    give_disease_mana(&mut state);

    let tokens = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_EARTH_ELEMENTAL, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_EARTH_ELEMENTAL, 2)),
    ];
    execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default())
        .expect("enter combat");

    let p0_id = state.players[0].id.as_str().to_string();
    let p1_id = state.players[1].id.as_str().to_string();
    let e0_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let e1_id = state.combat.as_ref().unwrap().enemies[1].instance_id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Block;
        combat.combat_context = CombatContext::CooperativeAssault;
        combat.enemy_assignments = Some(BTreeMap::from([
            (p0_id, vec![e0_id.as_str().to_string()]),
            (p1_id, vec![e1_id.as_str().to_string()]),
        ]));
        // Both enemies are Cumbersome-zeroed, but only enemy_0 is assigned to P0.
        combat
            .cumbersome_attack_reductions
            .insert(e1_id.as_str().to_string(), BTreeMap::from([(0, 4)]));
    }

    let mut undo = UndoStack::new();
    for _ in 0..4 {
        checked(
            &mut state,
            &mut undo,
            &A::SpendMoveOnCumbersome {
                enemy_instance_id: e0_id.clone(),
            },
        );
    }

    cast_disease(&mut state, &mut undo);
    assert_eq!(count_disease_armor_modifiers(&state), 1);
    assert_eq!(
        enemy_armor_for_player(&state, 0, 0),
        1,
        "P0's Cumbersome-zeroed Earth Elemental must drop to Armor 1"
    );
    assert_eq!(
        enemy_armor_for_player(&state, 1, 1),
        5,
        "P1's Cumbersome-zeroed Earth Elemental must not be affected by P0's Disease"
    );
}
