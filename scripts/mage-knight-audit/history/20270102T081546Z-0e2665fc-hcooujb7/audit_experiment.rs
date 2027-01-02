// Independent adversarial verification for `combat-order` (20270102T064337Z-6f084038-q0vjpcj0).
//
// Supplies 100% zero-injection `from_setup` passing controls (1-variable isolating controls
// missing as separate passing checks in q0vjpcj0/run.json) paired 1:1 with `from_setup`
// failing witnesses for all 7 confirmed combat-order defects (8 checks):
//
// Cause 1 (SummonGreen recursive summon):
//   - control_c1_from_setup_shrouded_necromancers_non_summoner_deals_damage
//   - bug_c1_from_setup_shrouded_necromancers_does_not_chain_summoned_summoner
// Cause 2 (Ice Shield powered decoupled from blocking: RangedSiege + Whirlwind-skipped in Block):
//   - control_c2a_from_setup_ice_shield_basic_not_offered_in_ranged_siege
//   - bug_c2a_from_setup_ice_shield_powered_legal_and_reduces_armor_in_ranged_siege
//   - control_c2b_from_setup_ice_shield_powered_reduces_attacking_enemy_in_block
//   - bug_c2b_from_setup_ice_shield_powered_reduces_whirlwind_skipped_enemy_in_block
// Cause 3 (Defend auto-assignment depends on combat.enemies array order):
//   - control_c3_from_setup_defend_corrupted_first_allows_5_attack_on_elven_protectors
//   - bug_c3_from_setup_defend_elven_first_denies_5_attack_on_elven_protectors
// Cause 4 (SpendMoveOnCumbersome locks Move reduction to attack index 0):
//   - control_c4_from_setup_cumbersome_nv_attack_0_takes_1_wound
//   - bug_c4_from_setup_cumbersome_nv_attack_1_locks_move_to_attack_0
// Cause 5 (Counterattack PerEnemyBlocked ignores blocked Summoner attack):
//   - control_c5_from_setup_counterattack_counts_blocked_non_summoner
//   - bug_c5_from_setup_counterattack_ignores_blocked_summoner_attack
// Cause 6 (Possess on summoned enemy allows attacking its own returning Summoner):
//   - control_c6_from_setup_possess_forbids_attacking_possessed_non_summoner
//   - bug_c6_from_setup_possess_on_summoned_enemy_kills_own_summoner
// Cause 7 (Disease in Block phase misses Cumbersome-zeroed enemy):
//   - control_c7_from_setup_disease_in_attack_phase_reduces_cumbersome_zeroed_enemy
//   - bug_c7_from_setup_disease_in_block_phase_misses_cumbersome_zeroed_enemy

use mk_data::cards::{
    CARD_CHARM, CARD_COUNTERATTACK, CARD_CURE, CARD_DETERMINATION, CARD_ICE_SHIELD,
    CARD_KRANG_SAVAGE_HARVESTING, CARD_MARCH, CARD_RAGE, CARD_SHIELD_BASH, CARD_STAMINA,
    CARD_SWIFTNESS, CARD_TOVAK_COLD_TOUGHNESS, CARD_WHIRLWIND, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CORRUPTED_PRIESTS, ENEMY_EARTH_ELEMENTAL, ENEMY_ELEMENTAL_PRIESTS,
    ENEMY_ELVEN_PROTECTORS, ENEMY_GARGOYLE, ENEMY_GIBBERING_GHOULS, ENEMY_IRONCLADS, ENEMY_MEDUSA,
    ENEMY_ORC_STONETHROWERS, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_SHROUDED_NECROMANCERS,
};
use mk_data::scenarios::{
    apply_higher_level_variant, conquer_and_hold_2p_revealed, first_reconnaissance,
    realm_of_the_dead_solo, solo_conquest, SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
    SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_REALM_OF_THE_DEAD_SOLO, SCENARIO_SOLO_CONQUEST,
};
use mk_data::skills::{SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_KRANG_SHAMANIC_RITUAL};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_PREPARATION};
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat_resolution::{effective_enemy_armor, enemy_definition},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, SidewaysAs, TimeOfDay},
    hex::HexCoord,
    legal_action::{HigherLevelDraftAction, LegalAction as A},
    pending::{ActivePending, LevelUpRewardPhase},
    scoring::ExpansionId,
    state::GameState,
};

fn checked_p(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &A) {
    let ep = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, ep)
        .unwrap_or_else(|err| panic!("checked action {action:?} for p{player_idx} failed: {err:?}"));
}

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    checked_p(state, undo, 0, action);
}

fn find_checked_p(
    state: &GameState,
    undo: &UndoStack,
    player_idx: usize,
    pred: impl Fn(&A) -> bool,
) -> A {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    legal.actions.into_iter().find(pred).unwrap_or_else(|| {
        let all = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
        panic!("expected matching legal action for p{player_idx}; available: {all:?}");
    })
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    find_checked_p(state, undo, 0, pred)
}

fn resolve_first_choice_while_pending(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    while state.players[player_idx].pending.active.is_some() {
        let act = find_checked_p(state, undo, player_idx, |a| {
            matches!(a, A::ResolveChoice { .. })
        });
        checked_p(state, undo, player_idx, &act);
    }
}

fn hand_wounds(state: &GameState) -> usize {
    state.players[0]
        .hand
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

fn advance_to_phase_p(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, target: CombatPhase) {
    while let Some(phase) = state.combat.as_ref().map(|c| c.phase) {
        if phase == target {
            break;
        }
        checked_p(state, undo, player_idx, &A::EndCombatPhase);
    }
}

fn advance_to_phase(state: &mut GameState, undo: &mut UndoStack, target: CombatPhase) {
    advance_to_phase_p(state, undo, 0, target);
}

fn move_to_or_adjacent(
    s: &mut GameState,
    u: &mut UndoStack,
    player_idx: usize,
    target: HexCoord,
    adjacent_only: bool,
    keep_cards: &[&str],
) {
    for _ in 0..25 {
        let pos = s.players[player_idx].position.expect("player position");
        let dist = pos.distance(target);
        if (adjacent_only && dist == 1) || (!adjacent_only && dist == 0) {
            return;
        }
        let actions = enumerate_legal_actions_with_undo(s, player_idx, u).actions;
        if let Some(m) = actions
            .iter()
            .filter(|a| matches!(a, A::Move { .. }))
            .min_by_key(|a| match a {
                A::Move { target: t, .. } => {
                    if adjacent_only {
                        t.distance(target).abs_diff(1) * 10 + t.distance(target)
                    } else {
                        t.distance(target)
                    }
                }
                _ => 999,
            })
            .cloned()
        {
            if let A::Move { target: t, .. } = m {
                let improves = if adjacent_only {
                    t.distance(target) < dist || (dist == 0 && t.distance(target) == 1)
                } else {
                    t.distance(target) < dist
                };
                if improves {
                    checked_p(s, u, player_idx, &m);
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
        checked_p(s, u, player_idx, &move_card);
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

// =============================================================================
// CAUSE 1: Shrouded Necromancers (SummonGreen) recursive summon
// =============================================================================

fn run_c1_realm_of_the_dead(seed: u32, target: HexCoord) -> (Vec<String>, usize) {
    let cfg = realm_of_the_dead_solo();
    let mut s =
        create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_REALM_OF_THE_DEAD_SOLO);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    checked(
        &mut s,
        &mut u,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    move_to_or_adjacent(&mut s, &mut u, 0, target, true, &[]);
    checked(&mut s, &mut u, &A::ChallengeRampaging { hex: target });
    assert_eq!(
        s.combat.as_ref().unwrap().enemies[0].enemy_id.as_str(),
        ENEMY_SHROUDED_NECROMANCERS
    );
    // RangedSiege -> Block triggers resolve_summons.
    advance_to_phase(&mut s, &mut u, CombatPhase::Block);
    let active_attackers: Vec<String> = s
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
    (active_attackers, hand_wounds(&s))
}

#[test]
fn control_c1_from_setup_shrouded_necromancers_non_summoner_deals_damage() {
    // Pure from_setup (Realm of the Dead solo, Tovak, seed 2): Shrouded Necromancers at (1,-2)
    // draws non-summoner Dark Crusaders Green token Gibbering Ghouls (3 Phys) -> deals 2 wounds.
    let (attackers, wounds) = run_c1_realm_of_the_dead(2, HexCoord::new(1, -2));
    assert_eq!(attackers, vec![ENEMY_GIBBERING_GHOULS.to_string()]);
    assert_eq!(wounds, 2, "Gibbering Ghouls (3 Phys) vs Armor 2 Hero deals 2 wounds");
}

#[test]
fn bug_c1_from_setup_shrouded_necromancers_does_not_chain_summoned_summoner() {
    // Pure from_setup (Realm of the Dead solo, Tovak, seed 22): Shrouded Necromancers at (3,-2)
    // draws the second Shrouded Necromancers token (SummonGreen, 0 printed attack) from the
    // Dark Crusaders Green pile. resolve_summons runs a single pass and never chains its summon,
    // leaving a 0-attack summoner sitting idle in Block and dealing 0 wounds.
    let (attackers, wounds) = run_c1_realm_of_the_dead(22, HexCoord::new(3, -2));
    assert!(
        !attackers
            .iter()
            .any(|id| id == ENEMY_SHROUDED_NECROMANCERS || id == ENEMY_ORC_SUMMONERS),
        "Summoned summoner must recursively chain instead of sitting idle in Block; active_attackers={attackers:?}, wounds={wounds}"
    );
    assert!(
        wounds > 0,
        "Chained summon must deal non-zero damage to unblocked Armor 2 Hero (got {wounds} wounds)"
    );
}

// =============================================================================
// CAUSE 2: Ice Shield powered decoupled from blocking (RangedSiege & Whirlwind-skipped Block)
// =============================================================================

fn setup_c2_from_setup_ranged_siege() -> (GameState, UndoStack) {
    // Pure from_setup (Solo Conquest + Lost Legion + Higher-Level Start Level 10, Tovak, seed 8):
    // Draft Ice Shield + Whirlwind + Blue/White crystals, walk adjacent to Ironclads (Armor 3,
    // no Ice Resistance) at (1,-4), and challenge it -> combat begins in RangedSiege.
    let mut cfg = solo_conquest();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion];
    apply_higher_level_variant(&mut cfg, 10, None).unwrap();
    let mut s = create_solo_game_with_scenario(8, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    while let Some(ActivePending::LevelUpReward(r)) = &s.players[0].pending.active {
        if r.phase != LevelUpRewardPhase::SelectSkill {
            break;
        }
        checked(
            &mut s,
            &mut u,
            &A::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: false,
            },
        );
    }
    let (is_idx, ww_idx) = match &s.players[0].pending.active {
        Some(ActivePending::HigherLevelDraft(d)) => (
            d.drawn_aas
                .iter()
                .position(|c| c.as_str() == CARD_ICE_SHIELD)
                .expect("Ice Shield in draft"),
            d.drawn_spells
                .iter()
                .position(|c| c.as_str() == CARD_WHIRLWIND)
                .expect("Whirlwind in draft"),
        ),
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    };
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: is_idx },
        },
    );
    for _ in 0..3 {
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
                index: ww_idx,
                use_crystal: false,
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
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::White,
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
    let target = HexCoord::new(1, -4);
    move_to_or_adjacent(&mut s, &mut u, 0, target, true, &[CARD_ICE_SHIELD, CARD_WHIRLWIND]);
    checked(&mut s, &mut u, &A::ChallengeRampaging { hex: target });
    assert_eq!(s.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);
    assert_eq!(
        s.combat.as_ref().unwrap().enemies[0].enemy_id.as_str(),
        ENEMY_IRONCLADS
    );
    assert_eq!(current_enemy_armor(&s, 0), 3);
    (s, u)
}

#[test]
fn control_c2a_from_setup_ice_shield_basic_not_offered_in_ranged_siege() {
    let (s, u) = setup_c2_from_setup_ranged_siege();
    let legal = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
    assert!(
        !legal
            .iter()
            .any(|a| matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD)),
        "Control: Ice Shield basic (Ice Block 3) must not be offered in RangedSiege"
    );
}

#[test]
fn bug_c2a_from_setup_ice_shield_powered_legal_and_reduces_armor_in_ranged_siege() {
    let (mut s, mut u) = setup_c2_from_setup_ranged_siege();
    let legal = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
    if let Some(play_is) = legal
        .into_iter()
        .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD))
    {
        checked(&mut s, &mut u, &play_is);
        resolve_first_choice_while_pending(&mut s, &mut u, 0);
        let armor_after = current_enemy_armor(&s, 0);
        panic!(
            "Ice Shield powered was illegally offered in RangedSiege and reduced Ironclads Armor 3 -> {armor_after} without any block"
        );
    }
}

#[test]
fn control_c2b_from_setup_ice_shield_powered_reduces_attacking_enemy_in_block() {
    let (mut s, mut u) = setup_c2_from_setup_ranged_siege();
    advance_to_phase(&mut s, &mut u, CombatPhase::Block);
    let play_is = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD)
    });
    checked(&mut s, &mut u, &play_is);
    resolve_first_choice_while_pending(&mut s, &mut u, 0);
    assert_eq!(
        current_enemy_armor(&s, 0),
        1,
        "Control: Ice Shield powered reduces attacking Ironclads Armor 3 -> 1 in Block"
    );
}

#[test]
fn bug_c2b_from_setup_ice_shield_powered_reduces_whirlwind_skipped_enemy_in_block() {
    let (mut s, mut u) = setup_c2_from_setup_ranged_siege();
    advance_to_phase(&mut s, &mut u, CombatPhase::Block);
    let cast_ww = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WHIRLWIND)
    });
    checked(&mut s, &mut u, &cast_ww);
    resolve_first_choice_while_pending(&mut s, &mut u, 0);

    let legal = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
    if let Some(play_is) = legal
        .into_iter()
        .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_ICE_SHIELD))
    {
        checked(&mut s, &mut u, &play_is);
        resolve_first_choice_while_pending(&mut s, &mut u, 0);
    }
    let armor_after = current_enemy_armor(&s, 0);
    assert_eq!(
        armor_after, 3,
        "Ice Shield powered illegally reduced Armor of Whirlwind-skipped Ironclads from 3 to {armor_after}"
    );
}

// =============================================================================
// CAUSE 3: Defend auto-assignment depends on combat.enemies array order
// =============================================================================

fn run_c3_defend_from_setup(challenge_elven_first: bool) -> bool {
    // Pure from_setup (Conquer and Hold 2P Revealed + Lost Legion + Shades of Tezla + Level 6,
    // Tovak + Goldyx, seed 1968): Tovak moves 1 hex from (0,0) to (1,-1), adjacent to BOTH
    // Elven Protectors (Armor 4, Defend 2) at (1,-2) and Corrupted Priests (Armor 5, Defend 1)
    // at (2,-2). Swapping ONLY which hex is clicked first in ChallengeRampaging + AddRampagingHex
    // flips whether 5 Physical Melee Attack (Rage powered 4 + 1 sideways) can defeat Elven Protectors!
    let mut cfg = conquer_and_hold_2p_revealed();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    apply_higher_level_variant(&mut cfg, 6, None).unwrap();
    let mut s = create_multiplayer_game(
        1968,
        &[Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
    );
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    for p in 0..2 {
        while let Some(ActivePending::LevelUpReward(r)) = &s.players[p].pending.active {
            if r.phase != LevelUpRewardPhase::SelectSkill {
                break;
            }
            checked_p(
                &mut s,
                &mut u,
                p,
                &A::ChooseLevelUpSkill {
                    skill_index: 0,
                    from_common_pool: false,
                },
            );
        }
        for _ in 0..2 {
            checked_p(
                &mut s,
                &mut u,
                p,
                &A::ResolveHigherLevelDraft {
                    action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
                },
            );
        }
        if p == 0 {
            checked_p(
                &mut s,
                &mut u,
                p,
                &A::ResolveHigherLevelDraft {
                    action: HigherLevelDraftAction::BuyCrystal {
                        color: BasicManaColor::Red,
                    },
                },
            );
        }
        checked_p(
            &mut s,
            &mut u,
            p,
            &A::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );
    }
    while s.round_phase == RoundPhase::TacticsSelection {
        let sel = s.current_tactic_selector.as_ref().unwrap().as_str();
        let pidx = s.players.iter().position(|p| p.id.as_str() == sel).unwrap();
        let tac = if pidx == 0 {
            TACTIC_EARLY_BIRD
        } else {
            TACTIC_GREAT_START
        };
        let pick = find_checked_p(&s, &u, pidx, |a| {
            matches!(a, A::SelectTactic { tactic_id } if tactic_id.as_str() == tac)
        });
        checked_p(&mut s, &mut u, pidx, &pick);
    }
    assert_eq!(s.current_player_index, 0);
    let stand = HexCoord::new(1, -1);
    let elven_hex = HexCoord::new(1, -2);
    let corrupted_hex = HexCoord::new(2, -2);
    move_to_or_adjacent(&mut s, &mut u, 0, stand, false, &[CARD_RAGE]);

    let (first, second, expected_order, elven_idx) = if challenge_elven_first {
        (
            elven_hex,
            corrupted_hex,
            [ENEMY_ELVEN_PROTECTORS, ENEMY_CORRUPTED_PRIESTS],
            0usize,
        )
    } else {
        (
            corrupted_hex,
            elven_hex,
            [ENEMY_CORRUPTED_PRIESTS, ENEMY_ELVEN_PROTECTORS],
            1usize,
        )
    };
    checked(&mut s, &mut u, &A::ChallengeRampaging { hex: first });
    checked(&mut s, &mut u, &A::AddRampagingHex { hex: second });
    if s.combat.is_none() {
        checked(&mut s, &mut u, &A::ConfirmRampagingChallenge);
    }
    let actual_order: Vec<&str> = s
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .map(|e| e.enemy_id.as_str())
        .collect();
    assert_eq!(actual_order, expected_order.to_vec());

    advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
    let play_rage = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE)
    });
    checked(&mut s, &mut u, &play_rage);
    resolve_first_choice_while_pending(&mut s, &mut u, 0);
    let play_sw = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Attack, .. })
    });
    checked(&mut s, &mut u, &play_sw);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.physical, 5);

    checked(&mut s, &mut u, &A::SubsetSelect { index: elven_idx });
    checked(&mut s, &mut u, &A::SubsetConfirm);
    enumerate_legal_actions_with_undo(&s, 0, &u)
        .actions
        .contains(&A::ResolveAttack)
}

#[test]
fn control_c3_from_setup_defend_corrupted_first_allows_5_attack_on_elven_protectors() {
    assert!(
        run_c3_defend_from_setup(false),
        "Control: challenging [Corrupted Priests, Elven Protectors] lets 5 Attack defeat Elven Protectors (Armor 4 + Defend 1 = 5)"
    );
}

#[test]
fn bug_c3_from_setup_defend_elven_first_denies_5_attack_on_elven_protectors() {
    assert!(
        run_c3_defend_from_setup(true),
        "Swapping ONLY challenge click order to [Elven Protectors, Corrupted Priests] illegally denied 5 Attack on Elven Protectors because plan_defend locked self-Defend +2 (Armor 6) instead of allowing Corrupted Priests' Defend +1 (Armor 5)"
    );
}

// =============================================================================
// CAUSE 4: SpendMoveOnCumbersome locks Move reduction to attack index 0
// =============================================================================

fn run_c4_cumbersome_from_setup(nv_attack_index: usize) -> usize {
    // Pure from_setup (First Reconnaissance + Shades of Tezla + Level 4 [Armor 3], Braevalar,
    // seed 21): Draft Nature's Vengeance, challenge Elemental Priests ([3 Fire, 3 Ice]) at (1,-4).
    // In Block, activate Nature's Vengeance on `nv_attack_index` (-1 on chosen attack + enemy gains
    // Cumbersome), gain 2 Move via March basic, and spend both Move points via SpendMoveOnCumbersome.
    // Symmetric math vs Armor 3 Hero:
    // - NV on Attack 0 -> [2 Fire, 3 Ice] -> 2 Move zeroes Attack 0 -> [0 Fire, 3 Ice] -> 1 wound.
    // - NV on Attack 1 -> [3 Fire, 2 Ice] -> 2 Move SHOULD zero Attack 1 -> [3 Fire, 0 Ice] -> 1 wound,
    //   but SpendMoveOnCumbersome locks Move onto Attack 0 -> [1 Fire, 2 Ice] -> 2 wounds!
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    apply_higher_level_variant(&mut cfg, 4, None).unwrap();
    let mut s = create_solo_game_with_scenario(
        21,
        Hero::Braevalar,
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    while let Some(ActivePending::LevelUpReward(r)) = &s.players[0].pending.active {
        if r.phase != LevelUpRewardPhase::SelectSkill {
            break;
        }
        let idx = r
            .drawn_skills
            .iter()
            .position(|sk| sk.as_str() == SKILL_BRAEVALAR_NATURES_VENGEANCE)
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
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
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
    assert_eq!(s.players[0].armor, 3);
    let target = HexCoord::new(1, -4);
    move_to_or_adjacent(&mut s, &mut u, 0, target, true, &[CARD_MARCH]);
    checked(&mut s, &mut u, &A::ChallengeRampaging { hex: target });
    assert_eq!(
        s.combat.as_ref().unwrap().enemies[0].enemy_id.as_str(),
        ENEMY_ELEMENTAL_PRIESTS
    );
    advance_to_phase(&mut s, &mut u, CombatPhase::Block);

    checked(
        &mut s,
        &mut u,
        &A::UseSkill {
            skill_id: SKILL_BRAEVALAR_NATURES_VENGEANCE.into(),
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveChoice {
            choice_index: nv_attack_index,
        },
    );
    let play_march = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    checked(&mut s, &mut u, &play_march);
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
    advance_to_phase(&mut s, &mut u, CombatPhase::AssignDamage);
    hand_wounds(&s)
}

#[test]
fn control_c4_from_setup_cumbersome_nv_attack_0_takes_1_wound() {
    assert_eq!(
        run_c4_cumbersome_from_setup(0),
        1,
        "Control: Nature's Vengeance on Attack 0 + 2 Move zeroes Attack 0; remaining 3 Ice deals 1 wound to Armor 3 Hero"
    );
}

#[test]
fn bug_c4_from_setup_cumbersome_nv_attack_1_locks_move_to_attack_0() {
    let wounds = run_c4_cumbersome_from_setup(1);
    assert_eq!(
        wounds, 1,
        "Mirror (Nature's Vengeance on Attack 1 + 2 Move) must allow spending 2 Move on Attack 1 for 1 wound, but SpendMoveOnCumbersome forced both Move points onto Attack 0 and inflicted {wounds} wounds"
    );
}

// =============================================================================
// CAUSE 5: Counterattack (PerEnemyBlocked) ignores blocked Summoner attack
// =============================================================================

fn run_c5_counterattack_from_setup(seed: u32, target: HexCoord, expected_visible_enemy: &str) -> u32 {
    // Pure from_setup (Solo Conquest + Lost Legion + Level 6, Tovak):
    // Draft Counterattack + Blue crystal, challenge target rampager, block its attack in Block,
    // advance to Attack, play Counterattack Basic -> return normal Attack gained.
    let mut cfg = solo_conquest();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion];
    apply_higher_level_variant(&mut cfg, 6, None).unwrap();
    let mut s = create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    while let Some(ActivePending::LevelUpReward(r)) = &s.players[0].pending.active {
        if r.phase != LevelUpRewardPhase::SelectSkill {
            break;
        }
        checked(
            &mut s,
            &mut u,
            &A::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: false,
            },
        );
    }
    let ca_idx = match &s.players[0].pending.active {
        Some(ActivePending::HigherLevelDraft(d)) => d
            .drawn_aas
            .iter()
            .position(|c| c.as_str() == CARD_COUNTERATTACK)
            .expect("Counterattack in draft"),
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    };
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: ca_idx },
        },
    );
    let extra_blk = match &s.players[0].pending.active {
        Some(ActivePending::HigherLevelDraft(d)) => d
            .drawn_aas
            .iter()
            .position(|c| c.as_str() == CARD_SHIELD_BASH || c.as_str() == CARD_ICE_SHIELD)
            .unwrap_or(0),
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    };
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: extra_blk },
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
    move_to_or_adjacent(
        &mut s,
        &mut u,
        0,
        target,
        true,
        &[
            CARD_COUNTERATTACK,
            CARD_DETERMINATION,
            CARD_SHIELD_BASH,
            CARD_ICE_SHIELD,
            CARD_TOVAK_COLD_TOUGHNESS,
        ],
    );
    checked(&mut s, &mut u, &A::ChallengeRampaging { hex: target });
    advance_to_phase(&mut s, &mut u, CombatPhase::Block);
    let visible_id = s
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| !e.is_summoner_hidden)
        .expect("visible attacking enemy")
        .enemy_id
        .as_str()
        .to_string();
    assert_eq!(visible_id, expected_visible_enemy);

    for _ in 0..8 {
        let acts = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        if let Some(blk) = acts.iter().find(|a| matches!(a, A::DeclareBlock { .. })).cloned() {
            checked(&mut s, &mut u, &blk);
            if s.combat.as_ref().unwrap().enemies.iter().any(|e| e.is_blocked) {
                break;
            }
            continue;
        }
        let play = acts
            .iter()
            .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if matches!(card_id.as_str(), CARD_DETERMINATION | CARD_SHIELD_BASH | CARD_ICE_SHIELD | CARD_TOVAK_COLD_TOUGHNESS)))
            .or_else(|| acts.iter().find(|a| matches!(a, A::PlayCardBasic { card_id, .. } if matches!(card_id.as_str(), CARD_DETERMINATION | CARD_SHIELD_BASH | CARD_ICE_SHIELD | CARD_TOVAK_COLD_TOUGHNESS))))
            .or_else(|| acts.iter().find(|a| matches!(a, A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Block, .. } if card_id.as_str() != CARD_COUNTERATTACK)))
            .cloned()
            .expect("expected legal Block play");
        checked(&mut s, &mut u, &play);
        while s.players[0].pending.active.is_some() {
            let choice_idx = match &s.players[0].pending.active {
                Some(ActivePending::Choice(ch)) => ch
                    .options
                    .iter()
                    .position(|o| matches!(o, CardEffect::GainBlock { .. }))
                    .unwrap_or(0),
                _ => 0,
            };
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: choice_idx });
        }
    }
    assert!(s.combat.as_ref().unwrap().enemies.iter().any(|e| e.is_blocked));
    advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
    assert!(s.combat.as_ref().unwrap().all_damage_blocked_this_phase);
    let play_ca = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_COUNTERATTACK)
    });
    checked(&mut s, &mut u, &play_ca);
    s.players[0].combat_accumulator.attack.normal
}

#[test]
fn control_c5_from_setup_counterattack_counts_blocked_non_summoner() {
    // Seed 47: non-summoner Prowlers at (0,-3) blocked -> Counterattack basic yields 2 + 2 = 4.
    let atk = run_c5_counterattack_from_setup(47, HexCoord::new(0, -3), ENEMY_PROWLERS);
    assert_eq!(atk, 4, "Control: blocking Prowlers yields 4 Attack from Counterattack basic");
}

#[test]
fn bug_c5_from_setup_counterattack_ignores_blocked_summoner_attack() {
    // Seed 160: Orc Summoners at (1,-4) summons Gargoyle -> Gargoyle fully blocked ->
    // Counterattack basic yields only 2 instead of 4 because PerEnemyBlocked ignores summoners!
    let atk = run_c5_counterattack_from_setup(160, HexCoord::new(1, -4), ENEMY_GARGOYLE);
    assert_eq!(
        atk, 4,
        "Counterattack basic returned {atk} instead of 4 after blocking Orc Summoners' summoned Gargoyle"
    );
}

// =============================================================================
// CAUSE 6: Possess on summoned enemy allows attacking its own returning Summoner
// =============================================================================

fn run_c6_possess_night_from_setup(
    seed: u32,
    target: HexCoord,
    expected_visible_in_block: &str,
) -> (u32, u32, bool) {
    // Pure from_setup (Solo Conquest + Lost Legion + Level 10, Krang):
    // Draft Shamanic Ritual + Charm + White/Green crystals, legally advance Round 1 Day ->
    // Round 2 Night via DeclareRest/EndTurn, pick Preparation tactic to guarantee Charm in hand,
    // challenge target rampager, cast Possess (Charm powered) in Block with Shamanic Ritual Black
    // mana, advance to Attack, select enemy 0, and return (possessed_attack, armor, can_resolve).
    let mut cfg = solo_conquest();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion];
    apply_higher_level_variant(&mut cfg, 10, None).unwrap();
    let mut s = create_solo_game_with_scenario(seed, Hero::Krang, cfg, SCENARIO_SOLO_CONQUEST);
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
    let charm_idx = match &s.players[0].pending.active {
        Some(ActivePending::HigherLevelDraft(d)) => d
            .drawn_spells
            .iter()
            .position(|c| c.as_str() == CARD_CHARM)
            .expect("Charm in draft"),
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    };
    for _ in 0..4 {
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
                index: charm_idx,
                use_crystal: false,
            },
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::White,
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
            action: HigherLevelDraftAction::Finish,
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::SelectTactic {
            tactic_id: TACTIC_EARLY_BIRD.into(),
        },
    );
    // Legally advance Round 1 Day -> Round 2 Night TacticsSelection.
    for _ in 0..60 {
        if s.time_of_day == TimeOfDay::Night && s.round_phase == RoundPhase::TacticsSelection {
            break;
        }
        let acts = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        let next = acts
            .iter()
            .find(|a| matches!(a, A::EndTurn))
            .or_else(|| acts.iter().find(|a| matches!(a, A::DeclareRest)))
            .or_else(|| acts.iter().find(|a| matches!(a, A::CompleteRest { .. })))
            .or_else(|| acts.iter().find(|a| matches!(a, A::AnnounceEndOfRound)))
            .or_else(|| acts.iter().find(|a| matches!(a, A::ResolveChoice { .. })))
            .cloned()
            .expect("expected legal end-of-round action");
        checked(&mut s, &mut u, &next);
    }
    assert_eq!(s.time_of_day, TimeOfDay::Night);
    checked(
        &mut s,
        &mut u,
        &A::SelectTactic {
            tactic_id: TACTIC_PREPARATION.into(),
        },
    );
    if s.players[0].pending.active.is_some() {
        let charm_pos = s.players[0]
            .deck
            .iter()
            .position(|c| c.as_str() == CARD_CHARM)
            .unwrap_or(0);
        let acts = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        let pick = acts
            .iter()
            .find(|a| matches!(a, A::ResolveChoice { choice_index } if *choice_index == charm_pos))
            .or_else(|| acts.first())
            .cloned()
            .unwrap();
        checked(&mut s, &mut u, &pick);
    }
    move_to_or_adjacent(&mut s, &mut u, 0, target, true, &[CARD_CHARM]);
    checked(&mut s, &mut u, &A::ChallengeRampaging { hex: target });
    advance_to_phase(&mut s, &mut u, CombatPhase::Block);
    let vis_id = s
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| !e.is_summoner_hidden)
        .expect("visible enemy in Block")
        .enemy_id
        .as_str()
        .to_string();
    assert_eq!(vis_id, expected_visible_in_block);

    use_shamanic_ritual_black(&mut s, &mut u);
    let cast_possess = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CHARM)
    });
    checked(&mut s, &mut u, &cast_possess);
    resolve_first_choice_while_pending(&mut s, &mut u, 0);
    advance_to_phase(&mut s, &mut u, CombatPhase::Attack);

    let atk = s.players[0].combat_accumulator.attack.normal;
    let armor = current_enemy_armor(&s, 0);
    checked(&mut s, &mut u, &A::SubsetSelect { index: 0 });
    let can_kill = enumerate_legal_actions_with_undo(&s, 0, &u)
        .actions
        .contains(&A::ResolveAttack);
    (atk, armor, can_kill)
}

#[test]
fn control_c6_from_setup_possess_forbids_attacking_possessed_non_summoner() {
    // Seed 14 (Round 2 Night): Possess on Orc Stonethrowers (7 Phys, Armor 2; even halved for
    // Physical resistance 7/2 = 3 >= 2 Armor) grants 7 Phys yet properly forbids ResolveAttack!
    let (atk, armor, can_kill) =
        run_c6_possess_night_from_setup(14, HexCoord::new(1, -4), ENEMY_ORC_STONETHROWERS);
    assert_eq!(atk, 7);
    assert_eq!(armor, 2);
    assert!(
        !can_kill,
        "Control: PossessAttackRestriction must forbid attacking possessed Orc Stonethrowers itself"
    );
}

#[test]
fn bug_c6_from_setup_possess_on_summoned_enemy_kills_own_summoner() {
    // Seed 115 (Round 2 Night): Possess on Orc Summoners' summoned Medusa (6 Phys) grants 6 Phys
    // in Attack phase (vs returning Orc Summoners Armor 4, no resistances) and illegally allows
    // ResolveAttack because PossessAttackRestriction stored the deleted summoned instance ID!
    let (atk, armor, can_kill) =
        run_c6_possess_night_from_setup(115, HexCoord::new(1, -4), ENEMY_MEDUSA);
    assert_eq!(atk, 6);
    assert_eq!(armor, 4);
    assert!(
        !can_kill,
        "Possess on Orc Summoners' summoned Medusa illegally allowed ResolveAttack to kill returning Orc Summoners (Armor {armor}) with {atk} possessed Attack and 0 other attack"
    );
}

// =============================================================================
// CAUSE 7: Disease cast in Block phase misses Cumbersome-zeroed enemy
// =============================================================================

fn run_c7_disease_from_setup(cast_in_block: bool) -> u32 {
    // Pure from_setup (Solo Conquest + Lost Legion + Shades of Tezla + Level 6, Krang, seed 5183):
    // Draft Shamanic Ritual + Cure + Green/Blue crystals, enter revealed Dungeon at (1,-2) (Night
    // mana rules apply on Round 1 Day), draw Earth Elemental (4 Phys, Cumbersome, Armor 5), spend
    // 4 Move via 4x SpendMoveOnCumbersome to zero its attack, activate Shamanic Ritual for Black
    // mana, and compare casting Disease (Cure powered) in Attack phase vs in Block phase.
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
    move_to_or_adjacent(&mut s, &mut u, 0, dungeon, false, &[CARD_CURE, CARD_STAMINA, CARD_MARCH]);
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
            .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if matches!(card_id.as_str(), CARD_STAMINA | CARD_MARCH)))
            .or_else(|| acts.iter().find(|a| matches!(a, A::PlayCardBasic { card_id, .. } if matches!(card_id.as_str(), CARD_STAMINA | CARD_MARCH | CARD_SWIFTNESS | CARD_KRANG_SAVAGE_HARVESTING))))
            .or_else(|| acts.iter().find(|a| matches!(a, A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. } if card_id.as_str() != CARD_CURE)))
            .cloned()
            .expect("expected legal Move card for Cumbersome");
        checked(&mut s, &mut u, &mv);
        resolve_first_choice_while_pending(&mut s, &mut u, 0);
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
        let cast_disease = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE)
        });
        checked(&mut s, &mut u, &cast_disease);
        resolve_first_choice_while_pending(&mut s, &mut u, 0);
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
    } else {
        advance_to_phase(&mut s, &mut u, CombatPhase::Attack);
        let cast_disease = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CURE)
        });
        checked(&mut s, &mut u, &cast_disease);
        resolve_first_choice_while_pending(&mut s, &mut u, 0);
    }
    current_enemy_armor(&s, 0)
}

#[test]
fn control_c7_from_setup_disease_in_attack_phase_reduces_cumbersome_zeroed_enemy() {
    assert_eq!(
        run_c7_disease_from_setup(false),
        1,
        "Control: casting Disease in Attack phase reduces Cumbersome-zeroed Earth Elemental Armor 5 -> 1"
    );
}

#[test]
fn bug_c7_from_setup_disease_in_block_phase_misses_cumbersome_zeroed_enemy() {
    let armor = run_c7_disease_from_setup(true);
    assert_eq!(
        armor, 1,
        "Disease cast in Block phase left Cumbersome-zeroed Earth Elemental at Armor {armor} instead of 1"
    );
}
