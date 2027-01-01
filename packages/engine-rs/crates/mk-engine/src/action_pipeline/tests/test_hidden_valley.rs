use super::*;
use crate::client_state::to_client_state;
use crate::end_turn::{count_adjacent_site_hand_bonus, end_round, end_turn, EndTurnResult};
use crate::faction_scenarios::{
    apply_faction_tile_reveal_rules, check_faction_leader_scenario_end,
};
use crate::legal_actions::explore::{eligible_explore_slots, enumerate_free_explore_targets};
use crate::movement::{
    available_explore_points, draw_enemies_on_tile, execute_explore,
    find_provoked_rampaging_enemies, get_effective_explore_cost_for_state, hex_enemy_has_ambush,
    rotated_world_coord,
};
use crate::scoring::calculate_final_scores;
use crate::setup::{create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles};
use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_COURAGE, CARD_IMPROVISATION, CARD_MARCH, CARD_PROMISE,
    CARD_THREATEN, CARD_WOUND,
};
use mk_data::enemies::{get_enemy, ENEMY_CENTAUR_OUTRIDERS, ENEMY_PROWLERS};
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::offers::COMPETITIVE_SPELL_IDS;
use mk_data::scenarios::{
    hidden_valley_comp_2p, hidden_valley_comp_3p, hidden_valley_comp_4p, hidden_valley_coop_2p,
    hidden_valley_coop_3p, hidden_valley_coop_4p, hidden_valley_solo, solo_conquest,
    SCENARIO_HIDDEN_VALLEY_COMP_2P, SCENARIO_HIDDEN_VALLEY_COMP_3P, SCENARIO_HIDDEN_VALLEY_COMP_4P,
    SCENARIO_HIDDEN_VALLEY_COOP_2P, SCENARIO_HIDDEN_VALLEY_COOP_3P, SCENARIO_HIDDEN_VALLEY_COOP_4P,
    SCENARIO_HIDDEN_VALLEY_SOLO, SCENARIO_SOLO_CONQUEST,
};
use mk_data::skills::SKILL_NOROWAS_BRIGHT_NEGOTIATION;
use mk_data::tiles::{get_tile_hexes, is_city_tile};
use mk_types::effect::CardEffect;
use mk_types::hex::HexCoord;
use mk_types::ids::EnemyId;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierSource, RuleOverride,
};
use mk_types::pending::{
    ChoiceResolution, DiscardForBonusFilter, PendingChoice, PendingDiscardForBonus,
};
use mk_types::scoring::{
    AchievementMode, BaseScoreMode, ScoringModuleType, FACTION_ELEMENTALIST_SCORING_ID,
    OBJECTIVE_FACTION_LEADERS_DEFEATED, TITLE_GREATEST_ENEMY,
};

fn reveal_tile_at(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    rotation: u8,
    revealed_by: Option<&PlayerId>,
) {
    let tile_hexes = get_tile_hexes(tile_id).expect("tile hexes");
    let color = crate::movement::resolve_revealed_city_color(state, tile_id, tile_hexes);
    crate::movement::place_tile_on_map_with_city_color(
        &mut state.map,
        tile_id,
        center,
        tile_hexes,
        rotation,
        color,
    );
    crate::movement::register_revealed_cities_with_color(
        state, center, tile_hexes, rotation, color,
    );
    state.map.tiles.push(TilePlacement {
        tile_id,
        center_coord: center,
        revealed: true,
        rotation,
        revealed_by: revealed_by.cloned(),
    });
    if let Some(slot) = state.map.tile_slots.get_mut(&center.key()) {
        slot.filled = true;
    }
    draw_enemies_on_tile(state, tile_id, center, tile_hexes, rotation, revealed_by);
    apply_faction_tile_reveal_rules(state, tile_id, center, tile_hexes, rotation);
}

fn site_world_coord(
    tile_id: TileId,
    center: HexCoord,
    rotation: u8,
    site_type: SiteType,
) -> HexCoord {
    let hexes = get_tile_hexes(tile_id).expect("tile hexes");
    let hex = hexes
        .iter()
        .find(|h| h.site_type == Some(site_type))
        .expect("site hex on tile");
    rotated_world_coord(center, hex.local, rotation)
}

fn make_hex(coord: HexCoord, tile_id: TileId, terrain: Terrain) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id,
        site: None,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn new_solo_hv() -> GameState {
    let mut state = create_solo_game_with_scenario(
        42,
        Hero::Arythea,
        hidden_valley_solo(),
        SCENARIO_HIDDEN_VALLEY_SOLO,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state
}

fn place_at_explorable_edge(state: &mut GameState, player_idx: usize) -> HexCoord {
    let next_core = state.map.tile_deck.countryside.is_empty();
    let hex_coords: Vec<HexCoord> = state.map.hexes.values().map(|h| h.coord).collect();
    for coord in hex_coords {
        let targets = eligible_explore_slots(state, coord, next_core, 1);
        if let Some(&target) = targets.first() {
            state.players[player_idx].position = Some(coord);
            return target;
        }
    }
    panic!("expected at least one explorable edge hex");
}

#[test]
fn setup_all_seven_variants() {
    let comp_cases = [
        (2, hidden_valley_comp_2p(), SCENARIO_HIDDEN_VALLEY_COMP_2P, 5, 2, MapShape::Wedge, 5u8, TacticRemovalMode::RemoveTwo),
        (3, hidden_valley_comp_3p(), SCENARIO_HIDDEN_VALLEY_COMP_3P, 7, 3, MapShape::Wedge, 6u8, TacticRemovalMode::RemoveOne),
        (4, hidden_valley_comp_4p(), SCENARIO_HIDDEN_VALLEY_COMP_4P, 9, 4, MapShape::Open4, 7u8, TacticRemovalMode::None),
    ];
    for (count, config, id, expected_cs, expected_core, shape, leader_lvl, removal) in comp_cases {
        let heroes: Vec<Hero> = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas]
            .into_iter()
            .take(count)
            .collect();
        let mut state = create_multiplayer_game(10 + count as u32, &heroes, config, id);
        place_initial_tiles(&mut state);
        assert_eq!(state.scenario_config.map_shape, shape, "{id}");
        assert_eq!(state.scenario_config.countryside_tile_count, expected_cs, "{id}");
        assert_eq!(state.scenario_config.core_tile_count, expected_core, "{id}");
        assert_eq!(state.scenario_config.city_tile_count, 2, "{id}");
        assert_eq!(
            state.scenario_config.required_city_tiles,
            vec![TileId::Core7WhiteCity, TileId::Core5GreenCity],
            "{id}"
        );
        assert_eq!(state.scenario_config.total_rounds, 4, "{id}");
        assert_eq!(
            state.scenario_config.faction_tile_rules,
            FactionTileRules::HiddenValley,
            "{id}"
        );
        assert_eq!(
            state.scenario_config.end_trigger,
            ScenarioEndTrigger::FactionLeadersDefeated,
            "{id}"
        );
        assert_eq!(state.scenario_config.explore_cost_multiplier, 3, "{id}");
        assert!(state.scenario_config.allow_influence_for_explore, "{id}");
        assert!(state.scenario_config.ambush_non_setup_rampaging, "{id}");
        assert!(state.scenario_config.free_explore_on_elementalist_defeat, "{id}");
        assert!(!state.scenario_config.remove_competitive_spells, "{id}");
        assert!(!state.scenario_config.remove_interactive_skills, "{id}");
        assert_eq!(state.scenario_config.tactic_removal_mode, removal, "{id}");
        assert_eq!(
            state.faction_leaders[&Faction::Elementalist].initial_level,
            leader_lvl,
            "{id}"
        );
        assert_eq!(state.players[0].fame, 1, "{id}");
        assert_eq!(state.players[0].reputation, 2, "{id}");
        assert_eq!(state.source.dice.len(), count + 2 + 1, "{id}");
        assert_eq!(state.offers.units.len(), count + 2 + 1, "{id}");
        let city_tiles: Vec<TileId> = state
            .map
            .tile_deck
            .core
            .iter()
            .copied()
            .filter(|&t| is_city_tile(t))
            .collect();
        assert!(city_tiles.contains(&TileId::Core7WhiteCity), "{id}");
        assert!(city_tiles.contains(&TileId::Core5GreenCity), "{id}");
        assert_eq!(city_tiles.len(), 2, "{id}");
        for spell_id in COMPETITIVE_SPELL_IDS {
            assert!(
                state.decks.spell_deck.iter().any(|c| c.as_str() == spell_id)
                    || state.offers.spells.iter().any(|c| c.as_str() == spell_id),
                "expected competitive spell {spell_id} present in {id}"
            );
        }
        assert!(
            state
                .map
                .tiles
                .iter()
                .all(|t| state.map.setup_tile_ids.contains(&t.tile_id)),
            "all initial tiles must be tracked in setup_tile_ids for {id}"
        );
    }

    let coop_cases = [
        (2, hidden_valley_coop_2p(), SCENARIO_HIDDEN_VALLEY_COOP_2P, 6, 2, 8u8),
        (3, hidden_valley_coop_3p(), SCENARIO_HIDDEN_VALLEY_COOP_3P, 8, 3, 10u8),
        (4, hidden_valley_coop_4p(), SCENARIO_HIDDEN_VALLEY_COOP_4P, 10, 4, 12u8),
    ];
    for (count, config, id, expected_cs, expected_core, leader_lvl) in coop_cases {
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::VoteOne, "{id}");
        assert_eq!(config.dummy_tactic_order, DummyTacticOrder::BeforeHumans, "{id}");
        assert_eq!(config.city_tile_count, 2, "{id}");
        let heroes: Vec<Hero> = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas]
            .into_iter()
            .take(count)
            .collect();
        let mut state = create_multiplayer_game(20 + count as u32, &heroes, config, id);
        place_initial_tiles(&mut state);
        assert_eq!(state.scenario_config.map_shape, MapShape::Open5, "{id}");
        assert_eq!(state.scenario_config.countryside_tile_count, expected_cs, "{id}");
        assert_eq!(state.scenario_config.core_tile_count, expected_core, "{id}");
        assert_eq!(state.scenario_config.city_tile_count, 2, "{id}");
        assert_eq!(
            state.faction_leaders[&Faction::Elementalist].initial_level,
            leader_lvl,
            "{id}"
        );
        // Runtime tactic_removal_mode overrides VoteOne to None at 4 players.
        let expected_runtime_removal = if count == 4 {
            TacticRemovalMode::None
        } else {
            TacticRemovalMode::VoteOne
        };
        assert_eq!(
            state.scenario_config.tactic_removal_mode,
            expected_runtime_removal,
            "{id}"
        );
        assert!(state.scenario_config.remove_competitive_spells, "{id}");
        assert!(!state.scenario_config.remove_interactive_skills, "{id}");
        assert!(state.dummy_player.is_some(), "{id}");
        assert_eq!(state.source.dice.len(), count + 2 + 1, "{id}");
        assert_eq!(state.offers.units.len(), count + 2 + 1, "{id}");
        for spell_id in COMPETITIVE_SPELL_IDS {
            assert!(!state.decks.spell_deck.iter().any(|c| c.as_str() == spell_id), "{id}");
            assert!(!state.offers.spells.iter().any(|c| c.as_str() == spell_id), "{id}");
        }
        if count == 2 {
            end_round(&mut state);
            assert_eq!(state.offers.units.len(), count + 2 + 1, "{id} after end_round");
        }
    }

    let solo_cfg = hidden_valley_solo();
    assert_eq!(solo_cfg.dummy_tactic_order, DummyTacticOrder::AfterHumans);
    assert_eq!(solo_cfg.tactic_removal_mode, TacticRemovalMode::AllUsed);
    assert_eq!(solo_cfg.city_tile_count, 2);
    assert!(solo_cfg.remove_competitive_spells);
    assert!(!solo_cfg.remove_interactive_skills);
    let solo = new_solo_hv();
    assert_eq!(solo.scenario_config.map_shape, MapShape::Wedge);
    assert_eq!(solo.scenario_config.countryside_tile_count, 5);
    assert_eq!(solo.scenario_config.core_tile_count, 1);
    assert_eq!(solo.faction_leaders[&Faction::Elementalist].initial_level, 4);
    assert_eq!(solo.source.dice.len(), 1 + 2 + 1);
    assert_eq!(solo.offers.units.len(), 1 + 2 + 1);
    assert!(solo.dummy_player.is_some());
}

#[test]
fn explore_cost_multiplier_and_influence_first_deduction() {
    let mut state = new_solo_hv();
    assert_eq!(get_effective_explore_cost_for_state(&state, 0), 6);

    // ExploreCostReduction(1) applies before tripling: (2 - 1) * 3 = 3, NOT 5.
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_explore_reduce"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_NOROWAS_BRIGHT_NEGOTIATION),
            player_id: state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: ModifierEffect::ExploreCostReduction { amount: 1 },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    assert_eq!(get_effective_explore_cost_for_state(&state, 0), 3);
    state.active_modifiers.clear();

    // Reputation bonus must NOT leak into explore affordability.
    state.players[0].reputation = 7;
    state.players[0].move_points = 0;
    state.players[0].influence_points = 5;
    assert_eq!(available_explore_points(&state, 0), 5);
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(a, LegalAction::Explore { .. })),
        "reputation bonus must not count toward explore cost"
    );

    // Influence-only payment succeeds when raw influence >= 6.
    state.players[0].influence_points = 6;
    let target = place_at_explorable_edge(&mut state, 0);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::Explore { target_center: target }));
    execute_explore(&mut state, 0, target).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].move_points, 0);

    // Mixed payment deducts Influence first: 4 inf + 4 move, cost 6 => 0 inf, 2 move left.
    let mut mixed = new_solo_hv();
    mixed.players[0].influence_points = 4;
    mixed.players[0].move_points = 4;
    let target2 = place_at_explorable_edge(&mut mixed, 0);
    execute_explore(&mut mixed, 0, target2).unwrap();
    assert_eq!(mixed.players[0].influence_points, 0);
    assert_eq!(mixed.players[0].move_points, 2);
}

#[test]
fn influence_only_playable_outside_interaction_only_in_hidden_valley() {
    let mut hv = new_solo_hv();
    hv.players[0].hand = vec![
        CardId::from(CARD_PROMISE),
        CardId::from(CARD_THREATEN),
        CardId::from(CARD_MARCH),
    ];
    hv.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BRIGHT_NEGOTIATION));
    let undo = UndoStack::new();
    let hv_legal = enumerate_legal_actions_with_undo(&hv, 0, &undo);

    assert!(
        hv_legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE)),
        "Promise (influence-only) must be playable outside interaction in Hidden Valley"
    );
    assert!(
        hv_legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_THREATEN)),
        "Threaten (influence-only) must be playable outside interaction in Hidden Valley"
    );
    assert!(
        hv_legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)),
        "March (move-only) must remain playable outside interaction in Hidden Valley"
    );
    assert!(
        hv_legal.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id, .. } if skill_id.as_str() == SKILL_NOROWAS_BRIGHT_NEGOTIATION)),
        "Influence-only skill must be playable outside interaction in Hidden Valley"
    );
    // Sideways play outside interaction stays Move (not Influence).
    assert!(hv_legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Move, .. })));
    assert!(!hv_legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Influence, .. })));

    // Choice pending with Influence-only branch stays playable.
    hv.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_PROMISE)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![
            CardEffect::GainInfluence { amount: 2 },
            CardEffect::GainMove { amount: 2 },
        ],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let choice_legal = enumerate_legal_actions_with_undo(&hv, 0, &undo);
    assert!(choice_legal.actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    assert!(choice_legal.actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }));

    // DiscardForBonus with Influence-only option stays playable.
    hv.players[0].pending.active = Some(ActivePending::DiscardForBonus(PendingDiscardForBonus {
        source_card_id: CardId::from(CARD_IMPROVISATION),
        choice_options: vec![
            CardEffect::GainInfluence { amount: 3 },
            CardEffect::GainMove { amount: 3 },
        ],
        bonus_per_card: 3,
        max_discards: 1,
        discard_filter: DiscardForBonusFilter::AnyMaxOneWound,
    }));
    let dfb_legal = enumerate_legal_actions_with_undo(&hv, 0, &undo);
    assert!(
        dfb_legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ResolveDiscardForBonus { choice_index: 0, .. })),
        "DiscardForBonus influence option must be playable in Hidden Valley"
    );

    // Control: standard Solo Conquest STILL suppresses Influence-only plays outside interaction.
    let mut std_state = create_solo_game_with_scenario(
        42,
        Hero::Arythea,
        solo_conquest(),
        SCENARIO_SOLO_CONQUEST,
    );
    place_initial_tiles(&mut std_state);
    std_state.round_phase = RoundPhase::PlayerTurns;
    std_state.players[0].position = Some(HexCoord::new(0, 0));
    std_state.players[0].hand = vec![CardId::from(CARD_PROMISE), CardId::from(CARD_MARCH)];
    std_state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BRIGHT_NEGOTIATION));
    let std_legal = enumerate_legal_actions_with_undo(&std_state, 0, &undo);
    assert!(!std_legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE)));
    assert!(!std_legal.actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id, .. } if skill_id.as_str() == SKILL_NOROWAS_BRIGHT_NEGOTIATION)));

    // Blocking conditions suppress Influence-only plays outside interaction even in Hidden Valley.
    let mut blocked = new_solo_hv();
    blocked.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    assert!(!crate::faction_scenarios::can_use_influence_for_explore(&blocked, 0));
    blocked.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    blocked.players[0].flags.insert(PlayerFlags::IS_RESTING);
    assert!(!crate::faction_scenarios::can_use_influence_for_explore(&blocked, 0));
    blocked.players[0].flags.remove(PlayerFlags::IS_RESTING);
    blocked.map.tile_deck.countryside.clear();
    blocked.map.tile_deck.core.clear();
    assert!(!crate::faction_scenarios::can_use_influence_for_explore(&blocked, 0));

    // All-wounds hand before meeting the minimum turn requirement blocks influence-for-explore
    // even when deck is non-empty.
    let mut wounds_blocked = new_solo_hv();
    wounds_blocked.players[0].hand = vec![CardId::from(CARD_WOUND)];
    wounds_blocked.players[0].deck = vec![CardId::from(CARD_MARCH)];
    assert!(!crate::faction_scenarios::can_use_influence_for_explore(&wounds_blocked, 0));

    // Playing the last non-wound Influence card with an empty deck leaves only wounds in hand,
    // yet influence-for-explore and Explore itself must stay available (HV explore cost is 6).
    let mut after_last_card = new_solo_hv();
    let target_slot = place_at_explorable_edge(&mut after_last_card, 0);
    after_last_card.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_PROMISE)];
    after_last_card.players[0].deck.clear();
    after_last_card.players[0].influence_points = 4;
    let mut hv_undo = UndoStack::new();
    let epoch = after_last_card.action_epoch;
    crate::action_pipeline::apply_checked_action(
        &mut after_last_card,
        &mut hv_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 1,
            card_id: CardId::from(CARD_PROMISE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(after_last_card.players[0].hand, vec![CardId::from(CARD_WOUND)]);
    assert!(after_last_card.players[0].deck.is_empty());
    assert_eq!(after_last_card.players[0].influence_points, 6);
    assert!(crate::faction_scenarios::can_use_influence_for_explore(&after_last_card, 0));
    let explore_action = LegalAction::Explore {
        target_center: target_slot,
    };
    assert!(
        enumerate_legal_actions_with_undo(&after_last_card, 0, &hv_undo)
            .actions
            .contains(&explore_action),
        "Hidden Valley Explore with Influence must remain legal after playing the last non-wound card"
    );
    let tiles_before = after_last_card.map.tiles.len();
    let epoch = after_last_card.action_epoch;
    crate::action_pipeline::apply_checked_action(
        &mut after_last_card,
        &mut hv_undo,
        0,
        &explore_action,
        epoch,
    )
    .unwrap();
    assert_eq!(after_last_card.map.tiles.len(), tiles_before + 1);
    assert_eq!(after_last_card.players[0].influence_points, 0);
}

#[test]
fn ambush_excludes_setup_tiles_and_applies_to_explored_and_pursuers() {
    let mut state = new_solo_hv();
    let setup_tile = *state
        .map
        .setup_tile_ids
        .iter()
        .find(|&&t| t != TileId::StartingA)
        .unwrap();
    let setup_coord = HexCoord::new(1, -1);
    let mut setup_hex = make_hex(setup_coord, setup_tile, Terrain::Plains);
    setup_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    let elem_enemy = HexEnemy {
        token_id: EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_1")),
        color: EnemyColor::Green,
        is_revealed: true,
    };
    setup_hex.enemies.push(elem_enemy.clone());
    state.map.hexes.insert(setup_coord.key(), setup_hex);

    assert!(!hex_enemy_has_ambush(
        &state,
        &state.map.hexes[&setup_coord.key()],
        &elem_enemy
    ));
    let client_before = to_client_state(&state, &state.players[0].id);
    assert_eq!(client_before.map.hexes[&setup_coord.key()].has_ambush, None);

    // Explored tile rampaging Elementalist gains Ambush.
    let explored_coord = HexCoord::new(10, 0);
    let mid_coord = HexCoord::new(9, 0);
    let from_coord = HexCoord::new(8, 0);
    let to_coord = HexCoord::new(8, 1);
    state.map.hexes.insert(from_coord.key(), make_hex(from_coord, TileId::Countryside12, Terrain::Plains));
    state.map.hexes.insert(to_coord.key(), make_hex(to_coord, TileId::Countryside12, Terrain::Plains));
    state.map.hexes.insert(mid_coord.key(), make_hex(mid_coord, TileId::Countryside12, Terrain::Plains));
    let mut explored_hex = make_hex(explored_coord, TileId::Countryside12, Terrain::Plains);
    explored_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    explored_hex.enemies.push(elem_enemy.clone());
    state.map.hexes.insert(explored_coord.key(), explored_hex);
    state.map.setup_tile_ids.remove(&TileId::Countryside12);

    assert!(hex_enemy_has_ambush(
        &state,
        &state.map.hexes[&explored_coord.key()],
        &elem_enemy
    ));
    let client_after = to_client_state(&state, &state.players[0].id);
    assert_eq!(client_after.map.hexes[&explored_coord.key()].has_ambush, Some(true));

    // Distance 2 clear route provokes Ambush.
    assert!(find_provoked_rampaging_enemies(&state, 0, from_coord, to_coord).contains(&explored_coord));

    // AbilityNullifier suppresses Ambush in both engine logic and ClientHexState.has_ambush.
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_nullify_ambush"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_NOROWAS_BRIGHT_NEGOTIATION),
            player_id: state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: elem_enemy.token_id.as_str().to_string(),
        },
        effect: ModifierEffect::AbilityNullifier {
            ability: Some(EnemyAbilityType::Ambush),
            ignore_arcane_immunity: false,
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    assert!(!hex_enemy_has_ambush(
        &state,
        &state.map.hexes[&explored_coord.key()],
        &elem_enemy
    ));
    assert_eq!(
        to_client_state(&state, &state.players[0].id).map.hexes[&explored_coord.key()].has_ambush,
        None
    );
    state.active_modifiers.clear();

    // Mountain / Lake blocking all common neighbors suppresses Ambush provocation.
    state.map.hexes.get_mut(&mid_coord.key()).unwrap().terrain = Terrain::Mountain;
    let other_common = HexCoord::new(9, 1);
    state.map.hexes.insert(other_common.key(), make_hex(other_common, TileId::Countryside12, Terrain::Lake));
    assert!(!find_provoked_rampaging_enemies(&state, 0, from_coord, to_coord).contains(&explored_coord));
    state.map.hexes.get_mut(&mid_coord.key()).unwrap().terrain = Terrain::Plains;

    // IgnoreRampagingProvoke suppresses Ambush.
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_ignore_provoke"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_NOROWAS_BRIGHT_NEGOTIATION),
            player_id: state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::IgnoreRampagingProvoke,
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    assert!(find_provoked_rampaging_enemies(&state, 0, from_coord, to_coord).is_empty());
    state.active_modifiers.clear();

    // ChallengeRampaging still requires adjacency (distance 1).
    state.players[0].position = Some(from_coord);
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ChallengeRampaging { hex } if *hex == explored_coord)));

    // Pursuing Elementalist originating on a setup tile must NOT provoke via Ambush.
    state.map.hexes.get_mut(&explored_coord.key()).unwrap().rampaging_enemies.clear();
    state.map.hexes.get_mut(&explored_coord.key()).unwrap().enemies.clear();
    state.pursuing_enemies.push(PursuingEnemy {
        id: 1,
        token_id: EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_2")),
        enemy_id: EnemyId::from(ENEMY_CENTAUR_OUTRIDERS),
        color: EnemyColor::Green,
        target_player_id: state.players[0].id.clone(),
        coord: explored_coord,
        is_flipped: false,
        rampaging_type: Some(RampagingEnemyType::OrcMarauder),
        from_setup_tile: true,
    });
    assert!(
        !find_provoked_rampaging_enemies(&state, 0, from_coord, to_coord).contains(&explored_coord),
        "setup-tile pursuing Elementalist must not provoke via Ambush"
    );
    assert_eq!(
        to_client_state(&state, &state.players[0].id).map.hexes[&explored_coord.key()].has_ambush,
        None
    );

    // Pursuing Elementalist from a non-setup tile retains Ambush and projects has_ambush.
    state.pursuing_enemies[0].from_setup_tile = false;
    assert!(
        find_provoked_rampaging_enemies(&state, 0, from_coord, to_coord).contains(&explored_coord),
        "non-setup pursuing rampaging Elementalist must provoke via Ambush"
    );
    assert_eq!(
        to_client_state(&state, &state.players[0].id).map.hexes[&explored_coord.key()].has_ambush,
        Some(true)
    );
}

#[test]
fn friendly_green_city_white_city_keep_and_high_priestess_scoring() {
    let mut state = create_multiplayer_game(
        77,
        &[Hero::Arythea, Hero::Tovak],
        hidden_valley_comp_2p(),
        SCENARIO_HIDDEN_VALLEY_COMP_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    // Friendly Green City: conquered, no owner, 1 shield per human player (no Dummy shield), +1 hand limit, NW glade untouched.
    let green_center = HexCoord::new(6, 0);
    reveal_tile_at(&mut state, TileId::Core5GreenCity, green_center, 0, None);
    let green_city_coord = site_world_coord(TileId::Core5GreenCity, green_center, 0, SiteType::City);
    let green_site = state.map.hexes[&green_city_coord.key()].site.as_ref().unwrap();
    assert!(green_site.is_conquered);
    assert!(green_site.owner.is_none());
    assert_eq!(state.map.hexes[&green_city_coord.key()].shield_tokens.len(), 2);
    state.players[0].position = Some(green_city_coord);
    assert_eq!(count_adjacent_site_hand_bonus(&state, 0), 1);
    let nw_glade = site_world_coord(TileId::Core5GreenCity, green_center, 0, SiteType::MagicalGlade);
    assert!(!state.map.overlay_tiles.contains_key(&nw_glade.key()));

    // Verify solo Friendly Green City has NO Dummy shield.
    let mut solo = new_solo_hv();
    reveal_tile_at(&mut solo, TileId::Core5GreenCity, green_center, 0, None);
    let solo_shields = &solo.map.hexes[&green_city_coord.key()].shield_tokens;
    assert_eq!(solo_shields, &vec![solo.players[0].id.clone()]);

    // White City: center is HiddenValley + High Priestess (no liberation shield); Keep spawns 2 face-down Green Elementalists.
    let white_center = HexCoord::new(10, 0);
    reveal_tile_at(&mut state, TileId::Core7WhiteCity, white_center, 0, None);
    let white_city_coord = site_world_coord(TileId::Core7WhiteCity, white_center, 0, SiteType::City);
    assert_eq!(
        state.map.overlay_tiles[&white_city_coord.key()].overlay_type,
        OverlayTileType::HiddenValley
    );
    let lib = &state.map.liberation_sites[&white_city_coord.key()];
    assert!(!lib.shield_on_liberate);
    assert!(!lib.requires_sealing);
    assert_eq!(lib.reputation_bonus, 0);
    assert!(lib.reward.is_none());
    assert_eq!(
        state.faction_leaders[&Faction::Elementalist].position,
        Some(white_city_coord)
    );
    let keep_coord = site_world_coord(TileId::Core7WhiteCity, white_center, 0, SiteType::Keep);
    let keep_enemies = &state.map.hexes[&keep_coord.key()].enemies;
    assert_eq!(keep_enemies.len(), 2);
    for e in keep_enemies {
        assert!(!e.is_revealed);
        assert_eq!(e.color, EnemyColor::Green);
        assert_eq!(
            get_enemy(&enemy_id_from_token(&e.token_id)).unwrap().faction,
            Some(Faction::Elementalist)
        );
    }

    // Clear the SE Draconum on Core7WhiteCity so the isolated Keep/stronghold checks below
    // do not also provoke an Ambush rampager from the adjacent Lake hex.
    let se_coord = rotated_world_coord(white_center, HexCoord::new(0, 1), 0);
    if let Some(se_hex) = state.map.hexes.get_mut(&se_coord.key()) {
        se_hex.rampaging_enemies.clear();
        se_hex.enemies.clear();
    }

    // Re-assaulting an OtherPlayerKeep still draws 1 Gray token (not 2 Green Elementalists).
    let keep_hex = state.map.hexes.get_mut(&keep_coord.key()).unwrap();
    keep_hex.enemies.clear();
    let keep_site = keep_hex.site.as_mut().unwrap();
    keep_site.is_conquered = true;
    keep_site.owner = Some(state.players[1].id.clone());
    keep_hex.shield_tokens.push(state.players[1].id.clone());
    let origin = keep_coord.neighbors()[0];
    state.map.hexes.entry(origin.key()).or_insert_with(|| make_hex(origin, TileId::Core7WhiteCity, Terrain::Plains));
    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;
    state.players[1].position = Some(HexCoord::new(-1, 0));
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == keep_coord)
    });
    let keep_combat = state.combat.as_ref().expect("OtherPlayerKeep move must enter combat");
    assert_eq!(keep_combat.enemies.len(), 1);
    assert_eq!(
        get_enemy(&enemy_id_from_token(keep_combat.enemies[0].token_id().unwrap()))
            .unwrap()
            .color,
        EnemyColor::Gray
    );
    state.combat = None;

    // High Priestess stronghold assault is unfortified, withdraws on failure, and defeating her does NOT grant FreeExplore.
    let hp_origin = white_city_coord.neighbors()[0];
    state.map.hexes.entry(hp_origin.key()).or_insert_with(|| make_hex(hp_origin, TileId::Core7WhiteCity, Terrain::Plains));
    state.players[0].position = Some(hp_origin);
    state.players[0].move_points = 10;
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let rep_before_hp = state.players[0].reputation;
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == white_city_coord)
    });
    let hp_combat = state.combat.as_ref().expect("High Priestess stronghold move must enter combat");
    assert!(!hp_combat.is_at_fortified_site, "Hidden Valley stronghold assault must be unfortified");
    assert_eq!(state.players[0].reputation, rep_before_hp, "unfortified stronghold assault must not penalize reputation");
    // Fail assault -> withdraws to hp_origin.
    super::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.players[0].position, Some(hp_origin));
    assert!(state.players[0].pending.active.is_none());

    // Defeating High Priestess must NOT trigger FreeExplore.
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].move_points = 10;
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == white_city_coord)
    });
    for enemy in &mut state.combat.as_mut().unwrap().enemies {
        enemy.is_defeated = true;
    }
    super::combat_end::end_combat(&mut state, 0);
    assert!(state.players[0].pending.active.is_none(), "High Priestess defeat must not grant FreeExplore");

    // Greatest Enemy scoring: strictly Elementalist leader marked_levels (excluding Friendly Green City shields), tie-broken by highest marked level.
    let leader = state.faction_leaders.get_mut(&Faction::Elementalist).unwrap();
    leader.marked_levels.clear();
    leader.marked_levels.insert(2, state.players[0].id.clone());
    leader.marked_levels.insert(5, state.players[1].id.clone());
    leader.defeated = true;
    let scores = calculate_final_scores(&state);
    assert_eq!(scores.config.base_score_mode, BaseScoreMode::IndividualFame);
    assert_eq!(scores.config.achievements.mode, AchievementMode::Competitive);
    let p0_faction = scores
        .player_results
        .iter()
        .find(|r| r.player_id == state.players[0].id.as_str())
        .unwrap()
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Faction)
        .unwrap();
    let p1_faction = scores
        .player_results
        .iter()
        .find(|r| r.player_id == state.players[1].id.as_str())
        .unwrap()
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Faction)
        .unwrap();
    assert_eq!(p0_faction.breakdown[0].quantity, Some(1), "Friendly Green City shield must not be counted");
    assert_eq!(p0_faction.points, 0);
    assert_eq!(p1_faction.breakdown[0].quantity, Some(1), "Friendly Green City shield must not be counted");
    assert_eq!(
        p1_faction.title.as_ref().map(|t| t.name.as_str()),
        Some(TITLE_GREATEST_ENEMY)
    );
    assert_eq!(p1_faction.points, 5);
    assert_eq!(
        FACTION_ELEMENTALIST_SCORING_ID,
        match &scores.config.modules[0] {
            mk_types::scoring::ScoringModuleConfig::Faction(f) => f.faction_name.as_str(),
            _ => "",
        }
    );
}

#[test]
fn free_explore_triggers_prioritizes_rewards_skips_with_undo_and_handles_empty_deck() {
    let mut state = new_solo_hv();
    let hex_coord = HexCoord::new(5, 0);
    let mut hex = make_hex(hex_coord, TileId::Countryside12, Terrain::Plains);
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_1")),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_2")),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    state.map.hexes.insert(hex_coord.key(), hex);
    state.players[0].position = Some(HexCoord::new(0, 0));

    // Defeating 2 rampaging Elementalists in one combat queues FreeExplore { remaining: 2 } AFTER site rewards.
    let token_ids = vec![
        EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_1")),
        EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_2")),
    ];
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &token_ids,
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    for enemy in &mut state.combat.as_mut().unwrap().enemies {
        enemy.is_defeated = true;
    }
    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from(CARD_BANNER_OF_COURAGE),
    ];
    super::sites::queue_site_reward(&mut state, 0, SiteReward::Artifact { count: 1 });
    super::combat_end::end_combat(&mut state, 0);
    assert!(
        matches!(state.players[0].pending.active, Some(ActivePending::ArtifactSelection(_))),
        "interactive site reward must stay active ahead of FreeExplore"
    );
    assert!(
        state.players[0]
            .pending
            .deferred
            .iter()
            .any(|d| matches!(d, DeferredPending::FreeExplores(2))),
        "FreeExplores(2) must be deferred behind active site reward"
    );
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SelectArtifact { .. })
    });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::FreeExplore { remaining: 2 })
    ));

    // Free explore allows non-adjacent slot at 0 cost.
    let free_targets = enumerate_free_explore_targets(&state);
    assert!(!free_targets.is_empty());
    let chosen = *free_targets.last().unwrap();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::Explore { target_center: chosen }));
    assert!(legal.actions.contains(&LegalAction::SkipFreeExplore));

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Explore { target_center: chosen },
        legal.epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::FreeExplore { remaining: 1 })
    ));
    assert_eq!(state.players[0].move_points, 0);

    // SkipFreeExplore is undoable (UndoPolicy::Save).
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SkipFreeExplore, legal2.epoch)
        .unwrap();
    assert!(state.players[0].pending.active.is_none());
    let legal3 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal3.actions.contains(&LegalAction::Undo));
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal3.epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::FreeExplore { remaining: 1 })
    ));

    // Defeating a pursuing rampaging Elementalist also grants FreeExplore.
    let mut pursuer_state = new_solo_hv();
    let p_token = EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_2"));
    pursuer_state.pursuing_enemies.push(PursuingEnemy {
        id: 7,
        token_id: p_token.clone(),
        enemy_id: EnemyId::from(ENEMY_CENTAUR_OUTRIDERS),
        color: EnemyColor::Green,
        target_player_id: pursuer_state.players[0].id.clone(),
        coord: HexCoord::new(0, 0),
        is_flipped: false,
        rampaging_type: Some(RampagingEnemyType::OrcMarauder),
        from_setup_tile: false,
    });
    crate::combat::execute_enter_combat(
        &mut pursuer_state,
        0,
        &[p_token.clone()],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let ce = &mut pursuer_state.combat.as_mut().unwrap().enemies[0];
    ce.origin = CombatEnemyOrigin::Pursuer {
        pursuer_id: 7,
        token_id: p_token.clone(),
        color: EnemyColor::Green,
    };
    ce.is_defeated = true;
    super::combat_end::end_combat(&mut pursuer_state, 0);
    assert!(
        matches!(
            pursuer_state.players[0].pending.active,
            Some(ActivePending::FreeExplore { remaining: 1 })
        ),
        "defeating a pursuing rampaging Elementalist must grant FreeExplore"
    );

    // Non-rampaging Elementalist (Keep garrison) does NOT trigger Free Explore.
    let mut keep_state = new_solo_hv();
    let keep_coord = HexCoord::new(6, 0);
    let mut keep_hex = make_hex(keep_coord, TileId::Core7WhiteCity, Terrain::Plains);
    keep_hex.site = Some(Site {
        site_type: SiteType::Keep,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    keep_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_3")),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    keep_state.map.hexes.insert(keep_coord.key(), keep_hex);
    crate::combat::execute_enter_combat(
        &mut keep_state,
        0,
        &[EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_3"))],
        true,
        Some(keep_coord),
        Default::default(),
    )
    .unwrap();
    keep_state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    super::combat_end::end_combat(&mut keep_state, 0);
    assert!(keep_state.players[0].pending.active.is_none());

    // Non-Elementalist rampager does NOT trigger Free Explore.
    let mut non_elem = new_solo_hv();
    let orc_coord = HexCoord::new(7, 0);
    let mut orc_hex = make_hex(orc_coord, TileId::Countryside12, Terrain::Plains);
    orc_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    orc_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    non_elem.map.hexes.insert(orc_coord.key(), orc_hex);
    crate::combat::execute_enter_combat(
        &mut non_elem,
        0,
        &[EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"))],
        false,
        Some(orc_coord),
        Default::default(),
    )
    .unwrap();
    non_elem.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    super::combat_end::end_combat(&mut non_elem, 0);
    assert!(non_elem.players[0].pending.active.is_none());

    // Empty tile deck discards FreeExplore cleanly without deadlocking.
    let mut empty_deck = new_solo_hv();
    empty_deck.map.tile_deck.countryside.clear();
    empty_deck.map.tile_deck.core.clear();
    super::sites::queue_free_explores(&mut empty_deck, 0, 1);
    assert!(empty_deck.players[0].pending.active.is_none());
    assert!(empty_deck.players[0].pending.deferred.is_empty());

    // Exhausting the final tile mid-FreeExplore { remaining: 2 } clears pending.active cleanly.
    let mut one_tile = new_solo_hv();
    let last_tile = one_tile.map.tile_deck.countryside.pop().unwrap();
    one_tile.map.tile_deck.countryside.clear();
    one_tile.map.tile_deck.core.clear();
    one_tile.map.tile_deck.countryside.push(last_tile);
    one_tile.players[0].pending.active = Some(ActivePending::FreeExplore { remaining: 2 });
    let last_target = *enumerate_free_explore_targets(&one_tile).first().unwrap();
    let mut last_undo = UndoStack::new();
    apply_enumerated(&mut one_tile, &mut last_undo, |a| {
        matches!(a, LegalAction::Explore { target_center } if *target_center == last_target)
    });
    assert!(
        one_tile.players[0].pending.active.is_none(),
        "FreeExplore must clear once tile deck is exhausted"
    );

    // Free Explore still enforces Wedge coastline (when next tile is core) and tile adjacency.
    let mut core_only = new_solo_hv();
    core_only.map.tile_deck.countryside.clear();
    let free_core_targets = enumerate_free_explore_targets(&core_only);
    for target in &free_core_targets {
        assert!(!core_only.map.tile_slots[&target.key()].filled);
        let touches_map = core_only
            .map
            .tiles
            .iter()
            .any(|t| t.center_coord.distance(*target) <= 3);
        assert!(touches_map, "free explore target {target:?} must adjoin the existing map");
        let slot = &core_only.map.tile_slots[&target.key()];
        assert!(
            !crate::legal_actions::explore::is_coastline_slot(
                slot,
                core_only.scenario_config.map_shape,
                &core_only.map.tile_slots
            ),
            "core free explore target {target:?} must not lie on Wedge coastline"
        );
    }
    assert!(
        eligible_explore_slots(&core_only, HexCoord::new(0, 0), true, 1).is_empty()
            || !free_core_targets.is_empty(),
        "Wedge coastline core check executed"
    );
}

#[test]
fn end_trigger_coop_solo_scoring_and_real_defeat() {
    // Coop victory scoring: +20 objective + 20 participation + 30 early round + 1/dummy card + 5 unannounced.
    let mut coop = create_multiplayer_game(
        99,
        &[Hero::Arythea, Hero::Tovak],
        hidden_valley_coop_2p(),
        SCENARIO_HIDDEN_VALLEY_COOP_2P,
    );
    place_initial_tiles(&mut coop);
    coop.round = 3; // 1 early round before limit 4
    coop.end_of_round_announced_by = None;
    let leader = coop.faction_leaders.get_mut(&Faction::Elementalist).unwrap();
    leader.marked_levels.insert(4, coop.players[0].id.clone());
    leader.marked_levels.insert(8, coop.players[1].id.clone());
    leader.defeated = true;
    check_faction_leader_scenario_end(&mut coop);
    assert!(coop.scenario_end_triggered);
    assert_eq!(coop.final_turns_remaining, Some(3));
    let dummy_remaining = coop.dummy_player.as_ref().unwrap().deck.len() as i32;
    let scores = calculate_final_scores(&coop);
    assert_eq!(scores.objective_completed, Some(true));
    assert_eq!(scores.config.base_score_mode, BaseScoreMode::LowestFame);
    assert_eq!(scores.config.achievements.mode, AchievementMode::CoopBestOnly);
    let obj_mod = scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    assert_eq!(obj_mod.points, 40);
    assert!(matches!(
        &scores.config.modules[0],
        mk_types::scoring::ScoringModuleConfig::ObjectiveCompletion(o)
            if o.objectives[0].id == OBJECTIVE_FACTION_LEADERS_DEFEATED
    ));
    let time_mod = scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    assert_eq!(time_mod.points, 30 + dummy_remaining + 5);

    // Solo victory scoring: +20 objective (no participation bonus) + time efficiency.
    let mut solo_win = new_solo_hv();
    solo_win.round = 3;
    solo_win.end_of_round_announced_by = None;
    let solo_leader = solo_win.faction_leaders.get_mut(&Faction::Elementalist).unwrap();
    solo_leader.marked_levels.insert(4, solo_win.players[0].id.clone());
    solo_leader.defeated = true;
    let solo_dummy_remaining = solo_win.dummy_player.as_ref().unwrap().deck.len() as i32;
    let solo_scores = calculate_final_scores(&solo_win);
    assert_eq!(solo_scores.objective_completed, Some(true));
    assert_eq!(solo_scores.config.base_score_mode, BaseScoreMode::IndividualFame);
    assert_eq!(solo_scores.config.achievements.mode, AchievementMode::Solo);
    let solo_obj = solo_scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    assert_eq!(solo_obj.points, 20, "solo must award +20 with no participation bonus");
    let solo_time = solo_scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    assert_eq!(solo_time.points, 30 + solo_dummy_remaining + 5);

    // Real end_turn solo defeat at end of Round 4.
    let mut solo = new_solo_hv();
    solo.round = 4;
    solo.turn_order = vec![solo.players[0].id.clone()];
    solo.current_player_index = 0;
    solo.end_of_round_announced_by = Some(solo.players[0].id.clone());
    solo.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let res = end_turn(&mut solo, 0).unwrap();
    assert!(matches!(res, EndTurnResult::GameEnded));
    assert!(solo.winning_player_id.is_none());
    assert_eq!(solo.final_score_result.as_ref().unwrap().objective_completed, Some(false));

    // Real end_turn coop defeat at end of Round 4.
    let mut coop_defeat = create_multiplayer_game(
        101,
        &[Hero::Arythea, Hero::Tovak],
        hidden_valley_coop_2p(),
        SCENARIO_HIDDEN_VALLEY_COOP_2P,
    );
    coop_defeat.round_phase = RoundPhase::PlayerTurns;
    coop_defeat.round = 4;
    coop_defeat.turn_order = vec![coop_defeat.players[0].id.clone(), coop_defeat.players[1].id.clone()];
    coop_defeat.current_player_index = 0;
    coop_defeat.end_of_round_announced_by = Some(coop_defeat.players[0].id.clone());
    coop_defeat.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    coop_defeat.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let res1 = end_turn(&mut coop_defeat, 0).unwrap();
    if matches!(res1, EndTurnResult::NextPlayer { .. }) {
        let res2 = end_turn(&mut coop_defeat, 1).unwrap();
        assert!(matches!(res2, EndTurnResult::GameEnded));
    } else {
        assert!(matches!(res1, EndTurnResult::GameEnded));
    }
    assert!(coop_defeat.winning_player_id.is_none());
    assert_eq!(coop_defeat.final_score_result.as_ref().unwrap().objective_completed, Some(false));
}

#[test]
fn hidden_valley_free_explore_promotes_immediately_without_popping_deferred_combat_rewards() {
    let mut state = new_solo_hv();
    let hex_coord = HexCoord::new(5, 0);
    let mut hex = make_hex(hex_coord, TileId::Countryside12, Terrain::Plains);
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_1")),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    state.map.hexes.insert(hex_coord.key(), hex);
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.decks.artifact_deck_initialized = true;
    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from(CARD_BANNER_OF_COURAGE),
    ];

    let token_ids = vec![EnemyTokenId::from(format!("{ENEMY_CENTAUR_OUTRIDERS}_1"))];
    crate::combat::execute_enter_combat(
        &mut state,
        0,
        &token_ids,
        false,
        Some(hex_coord),
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;

    super::sites::defer_combat_reward(&mut state, 0, SiteReward::Artifact { count: 1 });
    super::combat_end::end_combat(&mut state, 0);

    // FreeExplore promotes immediately mid-turn; deferred combat Artifact waits for EndTurn.
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::FreeExplore { remaining: 1 })
    ));
    assert!(state.players[0].pending.deferred.iter().any(|d| matches!(
        d,
        DeferredPending::Rewards(r) if matches!(r.front(), Some(SiteReward::Artifact { count: 1 }))
    )));

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SkipFreeExplore)
    });
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.deferred.iter().any(|d| matches!(
        d,
        DeferredPending::Rewards(r) if matches!(r.front(), Some(SiteReward::Artifact { count: 1 }))
    )));

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ArtifactSelection(_))
    ));
}

