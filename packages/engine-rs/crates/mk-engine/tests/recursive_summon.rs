//! Regression tests for recursive summoning in `resolve_summons` (Issue #1931).
//!
//! Per the Shades of Tezla rulebook, official Mage Knight Compendium FAQ S2,
//! and #427, when a `SummonGreen` enemy (`Shrouded Necromancers` or Dark
//! Crusader Faction Leader Level 4) or a Red summon (`Dark Crusader` Level 10
//! substituting `Dragon Summoner`) draws another summoner, that summoned
//! summoner must recursively resolve its own summon instead of sitting idle
//! in Block with 0 attack.

use mk_data::cards::{
    CARD_KRANG_SAVAGE_HARVESTING, CARD_MARCH, CARD_STAMINA, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_AIR_ELEMENTAL, ENEMY_BLOOD_DEMON, ENEMY_DEATH_DRAGON, ENEMY_DRAGON_SUMMONER,
    ENEMY_GARGOYLE, ENEMY_GIBBERING_GHOULS, ENEMY_ORC_SUMMONERS, ENEMY_PAIN_WRAITH,
    ENEMY_SHROUDED_NECROMANCERS, ENEMY_SKELETAL_WARRIORS, ENEMY_VAMPIRE,
};
use mk_data::enemy_piles::{create_enemy_token_piles_with_options, format_enemy_token_id};
use mk_data::faction_leaders::ENEMY_DARK_CRUSADER_LEADER;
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
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, CombatContext, CombatPhase, Faction, Hero, SidewaysAs},
    hex::HexCoord,
    ids::EnemyTokenId,
    legal_action::LegalAction as A,
    scoring::ExpansionId,
    state::GameState,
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

fn active_enemy_ids(state: &GameState) -> Vec<&str> {
    state
        .combat
        .as_ref()
        .expect("in combat")
        .enemies
        .iter()
        .filter(|e| !e.is_summoner_hidden && !e.is_defeated)
        .map(|e| e.enemy_id.as_str())
        .collect()
}

fn setup_solo_combat_with_options(
    seed: u32,
    enemies: &[&str],
    sort_by_faction: bool,
    options: EnterCombatOptions,
) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    let mut state =
        create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut state);
    if sort_by_faction {
        state.enemy_tokens = create_enemy_token_piles_with_options(&mut state.rng, true);
    }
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
    execute_enter_combat(&mut state, 0, &tokens, false, None, options).expect("enter combat");
    (state, undo)
}

fn assign_all_remaining_damage_to_hero(state: &mut GameState, undo: &mut UndoStack) {
    while let Some(action) = enumerate_legal_actions_with_undo(state, 0, undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, A::AssignDamageToHero { .. }))
    {
        checked(state, undo, &action);
    }
}

fn setup_leader_combat(seed: u32, level: u8) -> (GameState, UndoStack) {
    let mut cfg = realm_of_the_dead_solo();
    cfg.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    cfg.initial_faction_leader_levels = [(Faction::DarkCrusaders, level)].into_iter().collect();
    let mut state =
        create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_REALM_OF_THE_DEAD_SOLO);
    place_initial_tiles(&mut state);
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
            level,
            None,
            true,
        )],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter leader combat");
    (state, undo)
}

fn move_adjacent(state: &mut GameState, undo: &mut UndoStack, target: HexCoord) {
    for _ in 0..25 {
        let pos = state.players[0].position.expect("player position");
        let dist = pos.distance(target);
        if dist == 1 {
            return;
        }
        let actions = enumerate_legal_actions_with_undo(state, 0, undo).actions;
        if let Some(m) = actions
            .iter()
            .filter(|a| matches!(a, A::Move { .. }))
            .min_by_key(|a| match a {
                A::Move { target: t, .. } => t.distance(target).abs_diff(1) * 10 + t.distance(target),
                _ => 999,
            })
            .cloned()
        {
            if let A::Move { target: t, .. } = m {
                if t.distance(target) < dist || (dist == 0 && t.distance(target) == 1) {
                    checked(state, undo, &m);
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
                        )
                )
            })
            .cloned()
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| {
                        matches!(
                            a,
                            A::PlayCardSideways {
                                sideways_as: SidewaysAs::Move,
                                ..
                            }
                        )
                    })
                    .cloned()
            })
            .expect("expected legal Move card to reach target hex");
        checked(state, undo, &move_card);
    }
    panic!("failed to move adjacent to {target:?} within 25 steps");
}

#[test]
fn control_shrouded_necromancers_non_summoner_deals_damage_and_cleans_up() {
    let (mut state, mut undo) = setup_solo_combat_with_options(
        320,
        &[ENEMY_SHROUDED_NECROMANCERS],
        false,
        EnterCombatOptions::default(),
    );
    let skeletal_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_SKELETAL_WARRIORS, 1));
    let gargoyle_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1));

    state.enemy_tokens.green_draw = vec![skeletal_token.clone()];
    state.enemy_tokens.green_discard.clear();
    state.enemy_tokens.brown_draw = vec![gargoyle_token.clone()];
    state.enemy_tokens.brown_discard.clear();

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    assert_eq!(active_enemy_ids(&state), vec![ENEMY_SKELETAL_WARRIORS]);
    assert_eq!(
        state.enemy_tokens.brown_draw,
        vec![gargoyle_token],
        "non-summoner Green draw must leave brown_draw untouched"
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
    assert_eq!(
        hand_wounds(&state),
        2,
        "Skeletal Warriors (3 Phys) vs Armor 2 Hero deals 2 wounds"
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(active_enemy_ids(&state), vec![ENEMY_SHROUDED_NECROMANCERS]);
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 1);
    assert_eq!(state.enemy_tokens.green_discard, vec![skeletal_token]);
}

#[test]
fn shrouded_necromancers_2hop_orc_summoners_chains_into_brown_and_cleans_up_in_attack() {
    let (mut state, mut undo) = setup_solo_combat_with_options(
        320,
        &[ENEMY_SHROUDED_NECROMANCERS],
        false,
        EnterCombatOptions::default(),
    );
    let root_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let orc_summoners_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1));
    let gargoyle_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1));

    state.enemy_tokens.green_draw = vec![orc_summoners_token.clone()];
    state.enemy_tokens.green_discard.clear();
    state.enemy_tokens.brown_draw = vec![gargoyle_token.clone()];
    state.enemy_tokens.brown_discard.clear();

    // RangedSiege -> Block triggers recursive resolve_summons and sets an undo checkpoint.
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    assert!(
        !undo.can_undo(),
        "chained summon draws reveal hidden tokens and must checkpoint undo"
    );
    assert_eq!(
        active_enemy_ids(&state),
        vec![ENEMY_GARGOYLE],
        "Shrouded Necromancers -> Orc Summoners must recursively chain into Brown Gargoyle"
    );
    assert!(state.enemy_tokens.green_draw.is_empty());
    assert!(state.enemy_tokens.brown_draw.is_empty());
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 2);
        assert!(combat.enemies[0].is_summoner_hidden);
        assert_eq!(
            combat.enemies[1].summoned_by_instance_id.as_ref(),
            Some(&root_id),
            "leaf summoned monster must link directly to root summoner"
        );
    }

    // Block -> AssignDamage: unblocked Gargoyle (5 Phys) deals 3 wounds to Armor 2 Hero.
    advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
    assert_eq!(
        hand_wounds(&state),
        3,
        "Chained Brown Gargoyle (5 Phys) vs Armor 2 Hero must deal 3 wounds"
    );

    // AssignDamage -> Attack: ONLY the original root Shrouded Necromancers returns;
    // both intermediate Orc Summoners and leaf Gargoyle return to their discard piles.
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].instance_id, root_id);
        assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_SHROUDED_NECROMANCERS);
        assert!(!combat.enemies[0].is_summoner_hidden);
    }
    assert_eq!(
        state.enemy_tokens.green_discard,
        vec![orc_summoners_token],
        "intermediate Orc Summoners token must be returned to green_discard"
    );
    assert_eq!(
        state.enemy_tokens.brown_discard,
        vec![gargoyle_token],
        "leaf Gargoyle token must be returned to brown_discard"
    );
}

#[test]
fn shrouded_necromancers_3hop_chain_faction_sorted_prefers_faction_and_routes_discards() {
    let (mut state, mut undo) = setup_solo_combat_with_options(
        321,
        &[ENEMY_SHROUDED_NECROMANCERS],
        true,
        EnterCombatOptions::default(),
    );
    let root_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();

    let shrouded_2 = EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 2));
    let orc_summoners_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1));
    let vampire_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_VAMPIRE, 1));
    let gargoyle_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1));
    let air_elem_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_AIR_ELEMENTAL, 1));

    // Set deterministic faction-sorted piles:
    // Hop 1 (DC Green): Shrouded Necromancers #2
    // Hop 2 (DC Green empty -> regular Green fallback): Orc Summoners #1
    // Hop 3 (DC Brown preferred over regular Brown, Elementalist untouched): Vampire #1 (5 Phys)
    {
        let dc = state
            .enemy_tokens
            .faction_piles
            .get_mut(&Faction::DarkCrusaders)
            .unwrap();
        dc.green_draw = vec![shrouded_2.clone()];
        dc.green_discard.clear();
        dc.brown_draw = vec![vampire_1.clone()];
        dc.brown_discard.clear();

        let elem = state
            .enemy_tokens
            .faction_piles
            .get_mut(&Faction::Elementalist)
            .unwrap();
        elem.brown_draw = vec![air_elem_1.clone()];
        elem.brown_discard.clear();

        state.enemy_tokens.green_draw = vec![orc_summoners_1.clone()];
        state.enemy_tokens.green_discard.clear();
        state.enemy_tokens.brown_draw = vec![gargoyle_1.clone()];
        state.enemy_tokens.brown_discard.clear();
    }

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    assert_eq!(active_enemy_ids(&state), vec![ENEMY_VAMPIRE]);
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 2);
        assert!(combat.enemies[0].is_summoner_hidden);
        assert_eq!(combat.enemies[1].summoned_by_instance_id.as_ref(), Some(&root_id));
    }
    // Regular brown and Elementalist piles untouched (DC Brown Vampire was preferred).
    assert_eq!(state.enemy_tokens.brown_draw, vec![gargoyle_1]);
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::Elementalist].brown_draw,
        vec![air_elem_1]
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
    assert_eq!(hand_wounds(&state), 3, "Vampire (5 Phys) vs Armor 2 deals 3 wounds");

    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].instance_id, root_id);
        assert!(!combat.enemies[0].is_summoner_hidden);
    }
    // Verify exact per-faction discard routing of every intermediate and leaf token.
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_discard,
        vec![shrouded_2]
    );
    assert_eq!(state.enemy_tokens.green_discard, vec![orc_summoners_1]);
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].brown_discard,
        vec![vampire_1]
    );
    assert!(state.enemy_tokens.brown_discard.is_empty());
}

#[test]
fn dark_crusader_leader_level_4_chains_summon_green_without_redrawing_intermediate() {
    let (mut state, mut undo) = setup_leader_combat(322, 4);
    let root_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();

    let shrouded_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1));
    let ghouls_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_GIBBERING_GHOULS, 1));
    let orc_summoners_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1));
    let pain_wraith_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_PAIN_WRAITH, 1));

    // Dark Crusader Level 4 has summons: [Green, Green].
    // Slot 1 draws Shrouded Necromancers #1 -> chains -> Gibbering Ghouls #1 (DC Green now empty).
    // Slot 2 MUST NOT redraw Shrouded Necromancers #1 from DC green_discard; instead it falls back
    // to regular Green -> Orc Summoners #1 -> chains -> Dark Crusaders Brown Pain Wraith #1.
    {
        let dc = state
            .enemy_tokens
            .faction_piles
            .get_mut(&Faction::DarkCrusaders)
            .unwrap();
        dc.green_draw = vec![shrouded_1.clone(), ghouls_1.clone()];
        dc.green_discard.clear();
        dc.brown_draw = vec![pain_wraith_1.clone()];
        dc.brown_discard.clear();

        state.enemy_tokens.green_draw = vec![orc_summoners_1.clone()];
        state.enemy_tokens.green_discard.clear();
        state.enemy_tokens.brown_draw.clear();
        state.enemy_tokens.brown_discard.clear();
    }

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    assert_eq!(
        active_enemy_ids(&state),
        vec![ENEMY_GIBBERING_GHOULS, ENEMY_PAIN_WRAITH]
    );
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 3);
        assert!(combat.enemies[0].is_faction_leader());
        assert!(combat.enemies[0].is_summoner_hidden);
        assert_eq!(combat.enemies[1].summoned_by_instance_id.as_ref(), Some(&root_id));
        assert_eq!(combat.enemies[2].summoned_by_instance_id.as_ref(), Some(&root_id));
    }

    // AssignDamage: two unblocked enemies (4 Phys + 4 Phys Paralyze); assign both to Hero.
    advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
    assign_all_remaining_damage_to_hero(&mut state, &mut undo);
    assert_eq!(hand_wounds(&state), 4, "4 Phys + 4 Phys vs Armor 2 Hero = 4 wounds");

    // Attack phase: ONLY Dark Crusader leader returns; all 4 tokens returned to exact piles.
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_DARK_CRUSADER_LEADER);
        assert!(!combat.enemies[0].is_summoner_hidden);
    }
    let dc_green_discard = &state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_discard;
    assert_eq!(dc_green_discard.len(), 2);
    assert!(dc_green_discard.contains(&shrouded_1));
    assert!(dc_green_discard.contains(&ghouls_1));
    assert_eq!(state.enemy_tokens.green_discard, vec![orc_summoners_1]);
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].brown_discard,
        vec![pain_wraith_1]
    );
}

#[test]
fn dark_crusader_leader_level_10_chains_dragon_summoner_double_summon() {
    let (mut state, mut undo) = setup_leader_combat(323, 10);
    let root_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();

    let death_dragon_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_DEATH_DRAGON, 1));
    let dragon_summoner_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_DRAGON_SUMMONER, 1));
    let vampire_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_VAMPIRE, 1));
    let blood_demon_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_BLOOD_DEMON, 1));

    // Dark Crusader Level 10 has summons: [Red, Red].
    // Slot 1 draws Death Dragon #1 (DC Red). Slot 2 falls back to regular Red -> Dragon Summoner
    // (2x Brown Summon) -> recursively draws both Vampire #1 and Blood Demon #1 (DC Brown).
    {
        let dc = state
            .enemy_tokens
            .faction_piles
            .get_mut(&Faction::DarkCrusaders)
            .unwrap();
        dc.red_draw = vec![death_dragon_1.clone()];
        dc.red_discard.clear();
        dc.brown_draw = vec![vampire_1.clone(), blood_demon_1.clone()];
        dc.brown_discard.clear();

        state.enemy_tokens.red_draw = vec![dragon_summoner_1.clone()];
        state.enemy_tokens.red_discard.clear();
    }

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    assert_eq!(
        active_enemy_ids(&state),
        vec![ENEMY_DEATH_DRAGON, ENEMY_VAMPIRE, ENEMY_BLOOD_DEMON]
    );
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 4);
        assert!(combat.enemies[0].is_summoner_hidden);
        for enemy in &combat.enemies[1..] {
            assert_eq!(enemy.summoned_by_instance_id.as_ref(), Some(&root_id));
        }
    }

    // AssignDamage -> Attack: Dragon Summoner in regular red_discard, DC tokens in DC discards.
    advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
    assign_all_remaining_damage_to_hero(&mut state, &mut undo);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_DARK_CRUSADER_LEADER);
        assert!(!combat.enemies[0].is_summoner_hidden);
    }
    assert_eq!(state.enemy_tokens.red_discard, vec![dragon_summoner_1]);
    assert_eq!(
        state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].red_discard,
        vec![death_dragon_1]
    );
    let dc_brown_discard = &state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].brown_discard;
    assert_eq!(dc_brown_discard.len(), 2);
    assert!(dc_brown_discard.contains(&vampire_1));
    assert!(dc_brown_discard.contains(&blood_demon_1));
}

#[test]
fn chained_summon_terminates_cleanly_when_downstream_pile_is_empty() {
    // Subcase A: Shrouded Necromancers #1 -> draws Shrouded Necromancers #2 -> Green pile empty.
    // Must NOT reshuffle Shrouded Necromancers #2 into itself or loop; root stays hidden in Block,
    // 0 wounds dealt, and in Attack ONLY root Shrouded Necromancers #1 returns while #2 is discarded.
    {
        let (mut state, mut undo) = setup_solo_combat_with_options(
            324,
            &[ENEMY_SHROUDED_NECROMANCERS],
            false,
            EnterCombatOptions::default(),
        );
        let root_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        let shrouded_2 = EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 2));

        state.enemy_tokens.green_draw = vec![shrouded_2.clone()];
        state.enemy_tokens.green_discard.clear();

        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
        assert_eq!(active_enemy_ids(&state), vec![ENEMY_SHROUDED_NECROMANCERS]);

        advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
        assert_eq!(hand_wounds(&state), 0);

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].instance_id, root_id);
        assert!(!combat.enemies[0].is_summoner_hidden);
        assert_eq!(state.enemy_tokens.green_discard, vec![shrouded_2]);
    }

    // Subcase B: Shrouded Necromancers #1 -> draws Orc Summoners #1 -> Brown pile empty.
    {
        let (mut state, mut undo) = setup_solo_combat_with_options(
            325,
            &[ENEMY_SHROUDED_NECROMANCERS],
            false,
            EnterCombatOptions::default(),
        );
        let root_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        let orc_summoners_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1));

        state.enemy_tokens.green_draw = vec![orc_summoners_1.clone()];
        state.enemy_tokens.green_discard.clear();
        state.enemy_tokens.brown_draw.clear();
        state.enemy_tokens.brown_discard.clear();

        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
        assert_eq!(active_enemy_ids(&state), vec![ENEMY_ORC_SUMMONERS]);

        advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
        assert_eq!(hand_wounds(&state), 0);

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].instance_id, root_id);
        assert!(!combat.enemies[0].is_summoner_hidden);
        assert_eq!(state.enemy_tokens.green_discard, vec![orc_summoners_1]);
    }
}

#[test]
fn chained_summon_inherits_root_city_bonus_and_cleans_up_on_early_combat_end() {
    // Part A: Red City grants Brutal to Physical attacks of city defenders and their summons.
    // Because the chained leaf Gargoyle links directly to the root city defender Shrouded
    // Necromancers, it inherits Red City Brutal (5 Phys -> 10 damage -> 5 wounds vs Armor 2 Hero).
    {
        let opts = EnterCombatOptions {
            city_color: Some(BasicManaColor::Red),
            ..EnterCombatOptions::default()
        };
        let (mut state, mut undo) =
            setup_solo_combat_with_options(326, &[ENEMY_SHROUDED_NECROMANCERS], false, opts);
        state.combat.as_mut().unwrap().enemies[0].is_required_for_conquest = true;

        let orc_summoners_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1));
        let gargoyle_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1));
        state.enemy_tokens.green_draw = vec![orc_summoners_1];
        state.enemy_tokens.green_discard.clear();
        state.enemy_tokens.brown_draw = vec![gargoyle_1];
        state.enemy_tokens.brown_discard.clear();

        advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
        assert_eq!(
            hand_wounds(&state),
            5,
            "chained Gargoyle (5 Phys + Red City Brutal = 10) vs Armor 2 Hero must deal 5 wounds"
        );
    }

    // Part B: GhostlyAttack ends combat immediately after AssignDamage (no Attack phase);
    // both intermediate Orc Summoners and leaf Gargoyle must be returned to their discard piles.
    {
        let opts = EnterCombatOptions {
            combat_context: CombatContext::GhostlyAttack,
            ..EnterCombatOptions::default()
        };
        let (mut state, mut undo) =
            setup_solo_combat_with_options(327, &[ENEMY_SHROUDED_NECROMANCERS], false, opts);

        let root_shrouded_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1));
        let orc_summoners_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1));
        let gargoyle_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1));
        state.enemy_tokens.green_draw = vec![orc_summoners_1.clone()];
        state.enemy_tokens.green_discard.clear();
        state.enemy_tokens.brown_draw = vec![gargoyle_1.clone()];
        state.enemy_tokens.brown_discard.clear();

        advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
        checked(&mut state, &mut undo, &A::EndCombatPhase);
        assert!(
            state.combat.is_none(),
            "GhostlyAttack combat must finish directly after AssignDamage"
        );
        // GhostlyAttack discards both the root encounter token and the intermediate Orc Summoners
        // to green_discard, plus the leaf Gargoyle to brown_discard.
        assert_eq!(state.enemy_tokens.green_discard.len(), 2);
        assert!(state.enemy_tokens.green_discard.contains(&orc_summoners_1));
        assert!(state.enemy_tokens.green_discard.contains(&root_shrouded_1));
        assert_eq!(state.enemy_tokens.brown_discard, vec![gargoyle_1]);
    }
}

#[test]
fn from_setup_realm_of_the_dead_shrouded_necromancers_chains_with_control() {
    let run_from_setup = |seed: u32, target: HexCoord| {
        let cfg = realm_of_the_dead_solo();
        let mut state = create_solo_game_with_scenario(
            seed,
            Hero::Tovak,
            cfg,
            SCENARIO_REALM_OF_THE_DEAD_SOLO,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        checked(
            &mut state,
            &mut undo,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        move_adjacent(&mut state, &mut undo, target);
        checked(&mut state, &mut undo, &A::ChallengeRampaging { hex: target });
        assert_eq!(
            state.combat.as_ref().unwrap().enemies[0].enemy_id.as_str(),
            ENEMY_SHROUDED_NECROMANCERS
        );

        advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
        let attackers_in_block: Vec<String> = active_enemy_ids(&state)
            .into_iter()
            .map(str::to_string)
            .collect();

        advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
        let wounds = hand_wounds(&state);

        advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
        let attackers_in_attack: Vec<String> = active_enemy_ids(&state)
            .into_iter()
            .map(str::to_string)
            .collect();
        let dc_green_discard_len =
            state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_discard.len();
        (attackers_in_block, wounds, attackers_in_attack, dc_green_discard_len)
    };

    // Matched passing control (seed 2 at (1,-2)): draws non-summoner Gibbering Ghouls -> 2 wounds.
    let (ctrl_block, ctrl_wounds, ctrl_attack, ctrl_dc_discard) =
        run_from_setup(2, HexCoord::new(1, -2));
    assert_eq!(ctrl_block, vec![ENEMY_GIBBERING_GHOULS.to_string()]);
    assert_eq!(ctrl_wounds, 2);
    assert_eq!(ctrl_attack, vec![ENEMY_SHROUDED_NECROMANCERS.to_string()]);
    assert_eq!(ctrl_dc_discard, 1);

    // Witness (seed 22 at (3,-2)): first Dark Crusaders Green draw is Shrouded Necromancers #2,
    // which must recursively chain to a real attacking Dark Crusaders Green monster.
    let (wit_block, wit_wounds, wit_attack, wit_dc_discard) =
        run_from_setup(22, HexCoord::new(3, -2));
    assert!(
        !wit_block
            .iter()
            .any(|id| id == ENEMY_SHROUDED_NECROMANCERS || id == ENEMY_ORC_SUMMONERS),
        "Chained summon must not leave a 0-attack summoner active in Block: {wit_block:?}"
    );
    assert!(
        wit_wounds > 0,
        "Chained summon must deal non-zero wounds to unblocked Armor 2 Hero (got {wit_wounds})"
    );
    assert_eq!(
        wit_attack,
        vec![ENEMY_SHROUDED_NECROMANCERS.to_string()],
        "Only the root Shrouded Necromancers must return in Attack phase"
    );
    assert_eq!(
        wit_dc_discard, 2,
        "Both intermediate Shrouded Necromancers #2 and leaf Dark Crusaders Green token must be discarded"
    );
}
