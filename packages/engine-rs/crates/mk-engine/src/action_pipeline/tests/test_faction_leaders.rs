use super::*;
use crate::client_state::to_client_state;
use crate::combat::{execute_enter_combat_entries, CombatEnemyEntry};
use crate::combat_resolution::enemy_definition;
use crate::setup::{try_create_multiplayer_game, try_create_solo_game_with_scenario, SetupError};
use mk_data::faction_leaders::{ENEMY_DARK_CRUSADER_LEADER, ENEMY_ELEMENTALIST_LEADER};
use mk_data::scenarios::{
    first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_FIRST_RECONNAISSANCE_2P,
};
use mk_types::effect::ScalingFactor;
use mk_types::enums::Faction::{DarkCrusaders, Elementalist};
use mk_types::hex::HexCoord;
use mk_types::pending::SelectEnemyTemplate;
use mk_types::scoring::ExpansionId;

pub(super) fn enter(state: &mut GameState, faction: Faction, level: u8) {
    execute_enter_combat_entries(
        state,
        0,
        &[CombatEnemyEntry::faction_leader(faction, level, None, true)],
        false,
        None,
        Default::default(),
    )
    .unwrap();
}

#[test]
fn dark_crusader_summons_are_visible_and_excluded_from_attack_only_effects() {
    let mut state = setup_playing_game(vec![]);
    enter(&mut state, DarkCrusaders, 10);
    let client = to_client_state(&state, &state.players[0].id);
    let visible = &client.combat.unwrap().enemies[0];
    assert_eq!(visible.summons, [EnemyColor::Red; 2]);
    assert!(visible.attacks.as_ref().unwrap().is_empty());
    let combat = state.combat.as_ref().unwrap();
    let eligible = |exclude_summoners| {
        crate::select_enemy::select_enemy_has_target(
            &state,
            0,
            combat,
            &SelectEnemyTemplate {
                exclude_summoners,
                ..Default::default()
            },
        )
    };
    assert!(eligible(false));
    assert!(!eligible(true));
}

pub(super) fn game(multiplayer: bool, levels: &[(Faction, u8)]) -> Result<GameState, SetupError> {
    let mut config = if multiplayer {
        mk_data::scenarios::first_reconnaissance_2p()
    } else {
        first_reconnaissance()
    };
    config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    config.initial_faction_leader_levels = levels.iter().copied().collect();
    if multiplayer {
        try_create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            config,
            SCENARIO_FIRST_RECONNAISSANCE_2P,
        )
    } else {
        try_create_solo_game_with_scenario(42, Hero::Arythea, config, SCENARIO_FIRST_RECONNAISSANCE)
    }
}

#[test]
fn scenario_markers_round_trip_without_drawing_enemies_or_rolling_rng() {
    for multiplayer in [false, true] {
        let base = game(multiplayer, &[]).unwrap();
        let snapshot = serde_json::to_value(&base).unwrap();
        assert!(snapshot.get("faction_leaders").is_none());
        assert!(snapshot["scenario_config"]
            .get("initial_faction_leader_levels")
            .is_none());
        let restored: GameState = serde_json::from_value(snapshot).unwrap();
        assert!(restored.faction_leaders.is_empty());
        let client = to_client_state(&base, &base.players[0].id);
        assert!(serde_json::to_value(client)
            .unwrap()
            .get("factionLeaders")
            .is_none());

        let mut state = game(multiplayer, &[(Elementalist, 12), (DarkCrusaders, 10)]).unwrap();
        assert_eq!(state.rng, base.rng);
        assert_eq!(state.enemy_tokens, base.enemy_tokens);
        let leader = state.faction_leaders.get_mut(&Elementalist).unwrap();
        assert_eq!(leader.initial_level, 12);
        assert_eq!(leader.current_level, 12);
        assert!(leader.marked_levels.is_empty() && leader.position.is_none() && !leader.defeated);
        leader.current_level = 9;
        leader.position = Some(HexCoord::new(2, -1));
        leader.marked_levels.insert(12, state.players[0].id.clone());
        let restored: GameState =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(restored.faction_leaders, state.faction_leaders);
        let client = to_client_state(&restored, &restored.players.last().unwrap().id);
        let [elementalist, dark] = client.faction_leaders.as_slice() else {
            panic!("expected both leaders")
        };
        assert_eq!(elementalist.leader_id.as_str(), ENEMY_ELEMENTALIST_LEADER);
        assert_eq!(
            (elementalist.initial_level, elementalist.current_level),
            (12, 9)
        );
        assert_eq!(elementalist.armor_elusive, Some(6));
        use EnemyColor::{Brown, Green, Red};
        assert_eq!(
            elementalist.accompanying_enemies,
            [Green, Green, Green, Brown, Brown, Red, Red]
        );
        assert_eq!(elementalist.attacks.len(), 3);
        assert_eq!(elementalist.position, Some(HexCoord::new(2, -1)));
        assert_eq!(elementalist.marked_levels[&12], state.players[0].id);
        assert_eq!(dark.leader_id.as_str(), ENEMY_DARK_CRUSADER_LEADER);
        assert_eq!(dark.summons, [EnemyColor::Red; 2]);
        assert!(dark.attacks.is_empty());
        let wire = serde_json::to_value(client).unwrap();
        assert_eq!(
            wire["factionLeaders"][0]["markedLevels"]["12"],
            state.players[0].id.as_str()
        );
    }
}

#[test]
fn invalid_levels_are_rejected_before_setup_or_combat_mutation() {
    for level in [0, 13] {
        for multiplayer in [true, false] {
            assert_eq!(
                game(multiplayer, &[(Elementalist, 1), (DarkCrusaders, level)]).unwrap_err(),
                SetupError::InvalidFactionLeaderLevel {
                    faction: DarkCrusaders,
                    level
                }
            );
        }
        let mut state = setup_playing_game(vec![]);
        state.players[0].healing_points = 2;
        let result = execute_enter_combat_entries(
            &mut state,
            0,
            &[
                CombatEnemyEntry::faction_leader(Elementalist, 1, None, true),
                CombatEnemyEntry::faction_leader(DarkCrusaders, level, None, true),
            ],
            false,
            None,
            Default::default(),
        );
        assert_eq!(
            result,
            Err(crate::combat::CombatError::InvalidLeaderLevel {
                faction: DarkCrusaders,
                level
            })
        );
        assert!(state.combat.is_none());
        assert_eq!(state.players[0].healing_points, 2);
    }
}

#[test]
fn combat_uses_entry_level_and_normal_arcane_immunity() {
    let mut state = game(false, &[(Elementalist, 9)]).unwrap();
    let pid = state.players[0].id.clone();
    enter(&mut state, Elementalist, 9);
    let view = to_client_state(&state, &pid);
    let first = &view.combat.unwrap().enemies[0];
    assert_eq!(first.leader_level, Some(9));
    assert!(first.is_faction_leader && !first.is_volkare);
    assert_eq!(first.faction, Some(Elementalist));
    assert_eq!((first.armor, first.effective_armor), (3, 6));
    assert_eq!(first.attacks.as_ref().unwrap().len(), 3);

    combat_end::end_combat(&mut state, 0);
    state
        .faction_leaders
        .get_mut(&Elementalist)
        .unwrap()
        .current_level = 2;
    enter(&mut state, Elementalist, 2);
    let enemy = &state.combat.as_ref().unwrap().enemies[0];
    let id = enemy.instance_id.clone();
    assert!(enemy.token_id().is_none() && !enemy.is_summoned());
    assert_eq!(enemy.attacks_blocked.len(), 1);
    let template = SelectEnemyTemplate {
        armor_change: -2,
        remove_resistances: true,
        attack_change: -2,
        ..Default::default()
    };
    apply_select_enemy_effects_pub(&mut state, 0, &None, id.as_str(), &template, None).unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let view = to_client_state(&state, &pid);
    let second = &view.combat.unwrap().enemies[0];
    assert_eq!(second.leader_level, Some(2));
    assert_eq!(second.effective_armor, 5);
    assert_eq!(
        second.effective_resistances.as_deref(),
        Some([ResistanceElement::Ice].as_slice())
    );
    assert_eq!(second.attack, 4);
    assert_eq!(second.attacks_damage_remaining[0].total_damage, 2);
    assert!(second.attacks_damage_remaining[0].is_paralyze);
}

#[test]
fn scaling_counts_only_faced_leaders_and_excludes_their_summons() {
    use crate::effect_queue::evaluate_scaling_pub as scale;
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    let mut state = game(true, &[(DarkCrusaders, 4)]).unwrap();
    enter(&mut state, DarkCrusaders, 4);
    let combat = state.combat.as_mut().unwrap();
    let leader = &mut combat.enemies[0];
    leader.is_blocked = true;
    let leader_id = leader.instance_id.clone();
    let mut summon = crate::combat::build_combat_enemy(
        CombatInstanceId::from(format!("summoned_{}", combat.enemies.len())),
        ENEMY_PROWLERS.into(),
        1,
        false,
        Some(leader_id.clone()),
        CombatEnemyOrigin::Summoned {
            token_id: format_enemy_token_id(ENEMY_PROWLERS, 1).into(),
            color: EnemyColor::Green,
        },
    );
    summon.is_blocked = true;
    assert_eq!(enemy_definition(&summon).unwrap().id, ENEMY_PROWLERS);
    combat.enemies.push(summon);
    combat.enemy_assignments =
        Some([(state.players[0].id.to_string(), vec![leader_id.to_string()])].into());
    for factor in [ScalingFactor::PerEnemy, ScalingFactor::PerEnemyBlocked] {
        assert_eq!(scale(&state, 0, &factor), 1);
        assert_eq!(scale(&state, 1, &factor), 0);
    }
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    assert_eq!(scale(&state, 0, &ScalingFactor::PerEnemy), 0);
}

#[test]
fn leader_cleanup_never_grants_token_rewards_or_discards_the_dial() {
    for just_fame in [false, true] {
        let mut config = first_reconnaissance();
        config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
        config.initial_faction_leader_levels.insert(Elementalist, 2);
        config.just_fame_variant = just_fame;
        let mut state = try_create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            config,
            SCENARIO_FIRST_RECONNAISSANCE,
        )
        .unwrap();
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0]
            .skills
            .push(mk_data::skills::SKILL_KRANG_PUPPET_MASTER.into());
        let enemies = state.enemy_tokens.clone();
        let rewards = state.faction_tokens.clone();
        assert_eq!(rewards.elementalist_draw.is_empty(), just_fame);
        let fame = state.players[0].fame;
        enter(&mut state, Elementalist, 2);
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
        combat.declared_attack_type = Some(CombatType::Melee);
        let attack = &mut state.players[0].combat_accumulator.attack;
        // Armor 5 per level: 10 marks both remaining levels of the level-2 leader.
        attack.normal = 10;
        attack.normal_elements.physical = 10;
        let mut undo = UndoStack::new();
        let result = apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveAttack)
        });
        assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert!(!result
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::FactionTokenDrawn { .. })));
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
        assert!(state.combat.is_none());
        assert_eq!(state.enemy_tokens, enemies);
        assert_eq!(state.faction_tokens, rewards);
        // Leaders pay printed Fame per marked level, never token or base Fame.
        assert_eq!(state.players[0].fame, fame + 6);
        assert!(state.players[0].keepable_enemy_tokens.is_empty());
        assert!(state.players[0].faction_tokens.is_empty());
    }
}

#[test]
fn combat_search_distinguishes_levels_with_identical_attack_counts() {
    use crate::combat_search::combat_transposition_key;

    let mut first = setup_playing_game(vec![]);
    let mut second = first.clone();
    enter(&mut first, Elementalist, 4);
    enter(&mut second, Elementalist, 6);
    assert_ne!(
        combat_transposition_key(&first),
        combat_transposition_key(&second)
    );
}

#[test]
fn saved_leader_rejects_invalid_dial_levels() {
    let state = game(false, &[(Elementalist, 12)]).unwrap();
    // Level 0 is the removed marker of a defeated leader, valid only for `current_level`.
    let mut defeated = serde_json::to_value(&state).unwrap();
    defeated["faction_leaders"].as_object_mut().unwrap().values_mut().next().unwrap()
        ["current_level"] = 0.into();
    assert!(serde_json::from_value::<GameState>(defeated).is_ok());
    for field in ["initial_level", "current_level"] {
        for level in [0, 13] {
            if field == "current_level" && level == 0 {
                continue;
            }
            let mut snapshot = serde_json::to_value(&state).unwrap();
            let leaders = snapshot["faction_leaders"].as_object_mut().unwrap();
            leaders.values_mut().next().unwrap()[field] = level.into();
            assert!(
                serde_json::from_value::<GameState>(snapshot).is_err(),
                "{field}={level}"
            );
        }
    }
}
