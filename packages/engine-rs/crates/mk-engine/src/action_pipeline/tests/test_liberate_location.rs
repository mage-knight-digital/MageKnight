use super::test_sites::place_player_on_site;
use super::*;
use crate::liberation::*;
use crate::movement::{execute_explore, execute_move, place_overlay_tile};
use mk_data::enemies::{ENEMY_PROWLERS, ENEMY_SHROUDED_NECROMANCERS, ENEMY_SKELETAL_WARRIORS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_types::hex::HexCoord;

fn spawn(count: u8) -> LiberationEnemySpawn {
    LiberationEnemySpawn {
        color: EnemyColor::Green,
        faction: None,
        count,
        is_revealed: false,
    }
}

fn rule(site_type: SiteType) -> LiberationLocationRule {
    LiberationLocationRule {
        site_type,
        spawns: vec![spawn(1)],
        reward_override: None,
        reputation_bonus_override: None,
        shield_on_liberate: true,
    }
}

fn can_enter(state: &GameState) -> bool {
    enumerate_legal_actions_with_undo(state, 0, &UndoStack::new())
        .actions
        .contains(&LegalAction::EnterSite)
}

fn enter(state: &mut GameState, undo: &mut UndoStack) {
    apply_enumerated(state, undo, |a| matches!(a, LegalAction::EnterSite));
}

fn end_phase(state: &mut GameState, undo: &mut UndoStack) -> ApplyResult {
    apply_enumerated(state, undo, |a| matches!(a, LegalAction::EndCombatPhase))
}

fn defeat_first(state: &mut GameState, undo: &mut UndoStack) {
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.siege = 5;
    attack.siege_elements.physical = 5;
    execute_attack(state, undo, CombatType::Siege, 1);
}

#[test]
fn graveyard_partial_victory_discards_guard_and_summon_then_rewards_only_the_return_visit() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let pos = place_player_on_site(&mut state, SiteType::Graveyard);
    let key = pos.key();
    let faction = Faction::DarkCrusaders;
    let first = EnemyTokenId::from(format_enemy_token_id(ENEMY_SKELETAL_WARRIORS, 1));
    let survivor = EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1));
    let summon = EnemyTokenId::from(format_enemy_token_id(ENEMY_SKELETAL_WARRIORS, 2));
    state
        .enemy_tokens
        .faction_piles
        .entry(faction)
        .or_default()
        .green_draw = vec![first.clone(), survivor.clone(), summon.clone()];
    let guards = LiberationEnemySpawn {
        faction: Some(faction),
        ..spawn(2)
    };
    mark_location_for_liberation(
        &mut state,
        pos,
        LiberationConfig::for_site(SiteType::Graveyard, vec![guards]),
    )
    .unwrap();
    assert!(state.map.hexes[&key].enemies.iter().all(|e| !e.is_revealed));
    enter(&mut state, &mut undo);
    assert!(state.map.hexes[&key].enemies.iter().all(|e| e.is_revealed));
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.combat_context, CombatContext::LiberateLocation);
    assert!(combat.units_allowed && combat.night_mana_rules);
    assert!(!combat.discard_enemies_on_failure && !combat.is_at_fortified_site);
    assert!(combat.enemies.iter().all(|e| e.is_required_for_conquest));
    defeat_first(&mut state, &mut undo);
    end_phase(&mut state, &mut undo);
    assert!(state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .any(|e| e.is_summoned()));
    state.players[0].combat_accumulator.block_elements.physical = 3;
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::DeclareBlock { .. })
    });
    end_phase(&mut state, &mut undo);
    end_phase(&mut state, &mut undo);
    let result = end_phase(&mut state, &mut undo);
    assert!(state.combat.is_none());
    assert!(!result
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::SiteConquered { .. })));
    let hex = &state.map.hexes[&key];
    assert_eq!(hex.enemies.len(), 1);
    assert_eq!(hex.enemies[0].token_id, survivor);
    let discard = &state.enemy_tokens.faction_piles[&faction].green_discard;
    assert_eq!(discard.len(), 2);
    assert!(discard.contains(&first) && discard.contains(&summon));
    assert!(hex.shield_tokens.is_empty());
    assert!(!hex.site.as_ref().unwrap().is_conquered);
    assert!(is_location_unliberated(&state, pos));
    assert_eq!(state.players[0].reputation, 0);
    assert!(state.players[0].pending.is_empty());
    assert!(!can_enter(&state));
    crate::end_turn::end_turn(&mut state, 0).unwrap();
    enter(&mut state, &mut undo);
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 1);
    defeat_first(&mut state, &mut undo);
    let result = end_phase(&mut state, &mut undo);
    assert!(is_location_liberated(&state, pos));
    let player = &state.players[0];
    assert_eq!(
        state.map.liberation_sites[&key].liberated_by.as_ref(),
        Some(&player.id)
    );
    let hex = &state.map.hexes[&key];
    assert!(hex.enemies.is_empty());
    assert_eq!(hex.shield_tokens, std::slice::from_ref(&player.id));
    assert_eq!(hex.site.as_ref().unwrap().owner.as_ref(), Some(&player.id));
    assert!(hex.site.as_ref().unwrap().is_conquered);
    assert_eq!(player.reputation, 1);
    assert!(player.pending.active.is_none());
    assert!(player.pending.deferred.iter().any(|d| matches!(
        d,
        mk_types::pending::DeferredPending::Rewards(r) if matches!(r.front(), Some(SiteReward::Spell { count: 1 }))
    )));
    assert_eq!(result.events.iter().filter(|e| matches!(e, GameEvent::SiteConquered { player_id, site_type: SiteType::Graveyard } if player_id == &player.id)).count(), 1);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Spell { count: 1 },
            ..
        })
    ));
}

#[test]
fn lazy_guards_require_full_batch_and_draw_once_even_at_x_space() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let pos = place_player_on_site(&mut state, SiteType::MagicalGlade);
    let key = pos.key();
    let player_id = state.players[0].id.clone();
    let projected = |s: &GameState| {
        crate::client_state::to_client_state(s, &player_id)
            .map
            .hexes[&key]
            .site
            .clone()
            .unwrap()
    };
    assert_eq!(projected(&state).requires_liberation, None);
    state.players[0].reputation = -7;
    state.enemy_tokens.clear();
    let mut config = LiberationConfig::for_site(SiteType::MagicalGlade, vec![spawn(1)]);
    config.spawn_immediately = false;
    mark_location_for_liberation(&mut state, pos, config).unwrap();
    assert_eq!(projected(&state).requires_liberation, Some(true));
    assert!(!can_enter(&state));
    state
        .enemy_tokens
        .green_draw
        .push(format_enemy_token_id(ENEMY_PROWLERS, 1).into());
    for flag in [
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_RESTED_THIS_TURN,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
    ] {
        state.players[0].flags.insert(flag);
        assert!(!can_enter(&state));
        state.players[0].flags.remove(flag);
    }
    assert!(can_enter(&state));
    assert!(state.map.hexes[&key].enemies.is_empty());
    enter(&mut state, &mut undo);
    assert!(state.map.liberation_sites[&key].pending_spawns.is_empty());
    assert!(state.map.hexes[&key].enemies[0].is_revealed);
    assert!(!state.combat.as_ref().unwrap().night_mana_rules);
    defeat_first(&mut state, &mut undo);
    end_phase(&mut state, &mut undo);
    assert_eq!(state.players[0].reputation, -6);
    assert!(state.players[0].pending.active.is_none());
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert!(
        matches!(&state.players[0].pending.active, Some(ActivePending::ArtifactSelection(a)) if a.keep_count == 1 && a.choices.len() == 2)
    );
    assert_eq!(projected(&state).requires_liberation, Some(true));
    assert!(projected(&state).is_conquered);
}

#[test]
fn failed_batch_is_atomic_even_after_a_discard_reshuffle() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let pos = place_player_on_site(&mut state, SiteType::HiddenValley);
    state.enemy_tokens.clear();
    state.enemy_tokens.green_discard = (1..=2)
        .map(|n| format_enemy_token_id(ENEMY_PROWLERS, n).into())
        .collect();
    let config = LiberationConfig::for_site(SiteType::HiddenValley, vec![spawn(2), spawn(1)]);
    let before = serde_json::to_value(&state).unwrap();
    assert_eq!(
        mark_location_for_liberation(&mut state, pos, config),
        Err(LiberationSetupError::InsufficientEnemyTokens {
            color: EnemyColor::Green,
            faction: None
        })
    );
    assert_eq!(before, serde_json::to_value(&state).unwrap());
}

#[test]
fn leader_can_guard_a_location_even_when_the_lazy_pile_is_empty() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let pos = place_player_on_site(&mut state, SiteType::Necropolis);
    let faction = Faction::DarkCrusaders;
    state.enemy_tokens.clear();
    let mut config = LiberationConfig::for_site(SiteType::Necropolis, vec![spawn(1)]);
    config.spawn_immediately = false;
    mark_location_for_liberation(&mut state, pos, config).unwrap();
    state.faction_leaders.insert(
        faction,
        FactionLeaderState {
            faction,
            initial_level: 6,
            current_level: 5,
            position: Some(pos),
            defeated: true,
            marked_levels: Default::default(),
        },
    );
    assert!(!can_enter(&state));
    state.faction_leaders.get_mut(&faction).unwrap().defeated = false;
    enter(&mut state, &mut undo);
    assert_eq!(
        state.map.liberation_sites[&pos.key()].pending_spawns,
        [spawn(1)]
    );
    let enemies = &state.combat.as_ref().unwrap().enemies;
    assert_eq!(enemies.len(), 1);
    assert!(enemies[0].is_required_for_conquest);
    assert_eq!(
        enemies[0].origin,
        CombatEnemyOrigin::FactionLeader {
            faction,
            level: 5,
            hex_coord: Some(pos)
        }
    );
    // A level-5 leader (Armor 4) needs five levels of damage (#530).
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.siege = 20;
    attack.siege_elements.physical = 20;
    execute_attack(&mut state, &mut undo, CombatType::Siege, 1);
    end_phase(&mut state, &mut undo);
    assert!(is_location_liberated(&state, pos));
}

#[test]
fn initial_overlay_allows_movement_and_honors_serialized_reward_and_shield_overrides() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let pos = HexCoord::new(1, 0);
    state
        .scenario_config
        .initial_overlays
        .push(ScenarioOverlayPlacement {
            coord: pos,
            overlay_type: OverlayTileType::HiddenValley,
        });
    let mut custom = rule(SiteType::HiddenValley);
    custom.reward_override = Some(None);
    custom.reputation_bonus_override = Some(3);
    custom.shield_on_liberate = false;
    state.scenario_config.liberation_rules =
        serde_json::from_value(serde_json::to_value([custom]).unwrap()).unwrap();
    state.map.tile_deck.countryside.clear();
    state.enemy_tokens.green_draw = vec![format_enemy_token_id(ENEMY_PROWLERS, 1).into()];
    crate::setup::place_initial_tiles(&mut state);
    assert!(is_location_unliberated(&state, pos));
    state.players[0].move_points = 2;
    state.players[0].reputation = 6;
    execute_move(&mut state, 0, pos).unwrap();
    assert_eq!(state.players[0].move_points, 0);
    assert!(state.combat.is_none());
    enter(&mut state, &mut undo);
    defeat_first(&mut state, &mut undo);
    end_phase(&mut state, &mut undo);
    assert!(is_location_liberated(&state, pos));
    assert_eq!(state.players[0].reputation, 7);
    assert!(state.players[0].pending.is_empty());
    assert!(state.map.hexes[&pos.key()].shield_tokens.is_empty());
    crate::end_turn::end_turn(&mut state, 0).unwrap();
    assert!(!can_enter(&state));
}

#[test]
fn exploration_marks_new_glade_once_and_overlay_replaces_the_rule() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.liberation_rules =
        vec![rule(SiteType::MagicalGlade), rule(SiteType::Graveyard)];
    state.players[0].position = Some(HexCoord::new(1, -1));
    state.players[0].move_points = 2;
    state.map.tile_deck.countryside = vec![TileId::Countryside1];
    let pos = HexCoord::new(3, -2);
    execute_explore(&mut state, 0, pos).unwrap();
    let key = pos.key();
    assert_eq!(
        state.map.liberation_sites[&key].reward,
        Some(SiteReward::Artifact { count: 1 })
    );
    apply_liberation_rules_on_coords(&mut state, &[pos]);
    assert_eq!(state.map.hexes[&key].enemies.len(), 1);
    place_overlay_tile(&mut state, OverlayTileType::Graveyard, pos).unwrap();
    assert!(!location_requires_liberation(&state, pos));
    assert!(state.map.hexes[&key].enemies.is_empty());
    apply_liberation_rules_on_coords(&mut state, &[pos]);
    assert_eq!(
        state.map.liberation_sites[&key].reward,
        Some(SiteReward::Spell { count: 1 })
    );
    assert_eq!(state.map.hexes[&key].enemies.len(), 1);
}

#[test]
fn exhausted_rule_stays_locked_until_the_whole_batch_is_available() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let pos = place_player_on_site(&mut state, SiteType::Necropolis);
    let mut rule = rule(SiteType::Necropolis);
    rule.spawns = vec![spawn(2)];
    state.scenario_config.liberation_rules.push(rule);
    state.enemy_tokens.clear();
    state
        .enemy_tokens
        .green_draw
        .push(format_enemy_token_id(ENEMY_PROWLERS, 1).into());
    apply_liberation_rules_on_coords(&mut state, &[pos]);
    assert!(is_location_unliberated(&state, pos));
    assert!(!can_enter(&state));
    state
        .enemy_tokens
        .green_discard
        .push(format_enemy_token_id(ENEMY_PROWLERS, 2).into());
    enter(&mut state, &mut UndoStack::new());
    assert_eq!(state.combat.unwrap().enemies.len(), 2);
}

#[test]
fn replacing_the_only_site_does_not_replenish_an_exhausted_artifact_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let pos = place_player_on_site(&mut state, SiteType::MagicalGlade);
    state.decks.artifact_deck = vec![CardId::from(mk_data::cards::CARD_BANNER_OF_COMMAND)];
    mark_location_for_liberation(
        &mut state,
        pos,
        LiberationConfig::for_site(SiteType::MagicalGlade, vec![]),
    )
    .unwrap();
    assert_eq!(state.decks.artifact_deck.len(), 1);
    state.decks.artifact_deck.clear();
    place_overlay_tile(&mut state, OverlayTileType::HiddenValley, pos).unwrap();
    mark_location_for_liberation(
        &mut state,
        pos,
        LiberationConfig::for_site(SiteType::HiddenValley, vec![]),
    )
    .unwrap();
    assert!(state.decks.artifact_deck.is_empty());
}

#[test]
fn oversized_guard_rules_are_rejected_before_map_setup() {
    let mut scenario = mk_data::scenarios::first_reconnaissance();
    let mut invalid = rule(SiteType::MagicalGlade);
    invalid.spawns = vec![spawn(MAX_HEX_ENEMIES as u8), spawn(1)];
    scenario.liberation_rules.push(invalid);
    assert_eq!(
        crate::setup::try_create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            scenario,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE
        )
        .unwrap_err(),
        crate::setup::SetupError::Liberation(LiberationSetupError::TooManyGuards(
            SiteType::MagicalGlade
        ))
    );
}

#[test]
fn impossible_artifact_choice_is_rejected_before_drawing_guards() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let pos = place_player_on_site(&mut state, SiteType::MagicalGlade);
    let mut config = LiberationConfig::for_site(SiteType::MagicalGlade, vec![spawn(1)]);
    config.reward = Some(SiteReward::Compound {
        rewards: vec![SiteReward::Artifact { count: 4 }],
    });
    let before = state.enemy_tokens.clone();
    assert_eq!(
        mark_location_for_liberation(&mut state, pos, config),
        Err(LiberationSetupError::InvalidReward(SiteType::MagicalGlade))
    );
    assert_eq!(before, state.enemy_tokens);
}

#[test]
fn compound_liberation_reward_promotes_every_choice_in_order() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let pos = place_player_on_site(&mut state, SiteType::MagicalGlade);
    state.enemy_tokens.green_draw = vec![format_enemy_token_id(ENEMY_PROWLERS, 1).into()];
    let mut config = LiberationConfig::for_site(SiteType::MagicalGlade, vec![spawn(1)]);
    let mut rewards = vec![SiteReward::CrystalChoice { count: 1 }; 7];
    rewards.push(SiteReward::Spell { count: 1 });
    config.reward = Some(SiteReward::Compound { rewards });
    mark_location_for_liberation(&mut state, pos, config).unwrap();
    enter(&mut state, &mut undo);
    defeat_first(&mut state, &mut undo);
    end_phase(&mut state, &mut undo);
    assert!(state.players[0].pending.active.is_none());
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    for _ in 0..7 {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveCrystalRollColor { .. })
        });
    }
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Spell { count: 1 },
            ..
        })
    ));
}

#[test]
fn existing_guards_must_be_followed_by_the_deferred_batch_before_liberation() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let pos = place_player_on_site(&mut state, SiteType::Graveyard);
    state.enemy_tokens.green_draw = (1..=2)
        .map(|n| format_enemy_token_id(ENEMY_PROWLERS, n).into())
        .collect();
    let mut config = LiberationConfig::for_site(SiteType::Graveyard, vec![spawn(1)]);
    mark_location_for_liberation(&mut state, pos, config.clone()).unwrap();
    config.spawn_immediately = false;
    mark_location_for_liberation(&mut state, pos, config).unwrap();
    enter(&mut state, &mut undo);
    defeat_first(&mut state, &mut undo);
    end_phase(&mut state, &mut undo);
    assert!(is_location_unliberated(&state, pos));
    assert_eq!(state.players[0].reputation, 0);
    assert!(state.players[0].pending.is_empty());
    crate::end_turn::end_turn(&mut state, 0).unwrap();
    enter(&mut state, &mut undo);
    assert_eq!(
        state.map.hexes[&pos.key()].enemies[0].token_id.as_str(),
        format_enemy_token_id(ENEMY_PROWLERS, 2)
    );
    defeat_first(&mut state, &mut undo);
    end_phase(&mut state, &mut undo);
    assert!(is_location_liberated(&state, pos));
    assert_eq!(state.players[0].reputation, 1);
}
