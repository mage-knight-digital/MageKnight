//! Integration and contract tests for Lost Legion Maze & Labyrinth sites (#532).

use super::*;
use crate::setup::create_two_player_game;
use mk_data::cards::{
    CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FEAR, CARD_CALL_TO_ARMS, CARD_MARCH,
};
use mk_data::units::{UNIT_FORESTERS, UNIT_HERBALIST, UNIT_PEASANTS};
use mk_types::hex::HexCoord;
use mk_types::ids::UnitInstanceId;
use mk_types::pending::ChoiceResolution;

fn place_player_on_site_for(
    state: &mut GameState,
    player_idx: usize,
    coord: HexCoord,
    site_type: SiteType,
) {
    let key = coord.key();
    let hex = state.map.hexes.entry(key).or_insert_with(|| HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });
    hex.site = Some(Site {
        site_type,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    state.players[player_idx].position = Some(coord);
}

#[test]
fn tile_reveal_does_not_predraw_enemies_on_maze_or_labyrinth() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let brown_before = state.enemy_tokens.brown_draw.len();
    let red_before = state.enemy_tokens.red_draw.len();

    let cs12_hexes = mk_data::tiles::get_tile_hexes(TileId::Countryside12).unwrap();
    let cs12_center = HexCoord::new(10, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Countryside12, cs12_center, cs12_hexes, 0, None);
    let maze_hex = state
        .map
        .hexes
        .values()
        .find(|h| h.site.as_ref().is_some_and(|s| s.site_type == SiteType::Maze));
    assert!(
        maze_hex.is_none_or(|h| h.enemies.is_empty()),
        "Maze must not pre-draw an enemy on tile reveal"
    );
    assert_eq!(state.enemy_tokens.brown_draw.len(), brown_before);

    let core9_hexes = mk_data::tiles::get_tile_hexes(TileId::Core9).unwrap();
    let core9_center = HexCoord::new(20, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Core9, core9_center, core9_hexes, 0, None);
    assert_eq!(
        state.enemy_tokens.red_draw.len(),
        red_before - 1,
        "Core9 has 1 rampaging Draconum only; Labyrinth must not pre-draw an enemy"
    );
}

#[test]
fn maze_entry_requires_fresh_move_preserves_leftover_and_supports_undo_and_abandon() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = HexCoord::new(0, 0);
    place_player_on_site_for(&mut state, 0, coord, SiteType::Maze);
    state.players[0].move_points = 3;
    let brown_before = state.enemy_tokens.brown_draw.len();

    let mut undo = UndoStack::new();
    // EnterSite with 0 ready units jumps straight into maze_entry and is reversible.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EnterSite));
    assert!(state.players[0].maze_entry.is_some());
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert_eq!(state.players[0].maze_entry.as_ref().unwrap().baseline_move_points, 3);
    assert!(undo.can_undo());

    // Undo restores pre-entry state cleanly.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::Undo));
    assert!(state.players[0].maze_entry.is_none());
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));

    // Re-enter and abandon before playing any card: sideways Move stays legal (no deadlock).
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EnterSite));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::AbandonMazeEntry));
    assert!(state.players[0].maze_entry.is_none());
    let after_abandon = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(after_abandon
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardSideways { sideways_as: SidewaysAs::Move, .. })));

    // Undo abandon -> back inside maze_entry -> play March (+2 fresh Move -> total 5, fresh 2).
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::Undo));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(state.players[0].move_points, 5);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .contains(&LegalAction::EnterMazePath { path: MazePath::Short }));
    assert!(!legal
        .actions
        .contains(&LegalAction::EnterMazePath { path: MazePath::Medium }));
    assert!(!legal
        .actions
        .contains(&LegalAction::EnterMazePath { path: MazePath::Long }));
    assert!(legal.actions.contains(&LegalAction::AbandonMazeEntry));

    // Committing to Short (2) deducts 2 (leaving 3 leftover Move intact), draws 1 Brown enemy,
    // and sets an undo checkpoint so the player cannot undo past the random enemy draw.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EnterMazePath { path: MazePath::Short })
    });
    assert_eq!(state.players[0].move_points, 3);
    assert_eq!(state.enemy_tokens.brown_draw.len(), brown_before - 1);
    assert!(!undo.can_undo());
    let combat = state.combat.as_ref().expect("should enter Maze combat");
    assert_eq!(combat.combat_context, CombatContext::MazeOrLabyrinth);
    assert_eq!(combat.maze_path, Some(MazePath::Short));
    assert!(!combat.units_allowed);
    assert!(combat.discard_enemies_on_failure);

    // Remaining 3 leftover Move points are still available for ConvertMoveToAttack / Cumbersome.
    assert_eq!(state.players[0].move_points, 3);
}

#[test]
fn maze_unit_lock_restricts_other_units_and_zero_units_blocks_bonds_and_all_channels() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_BANNER_OF_COURAGE, CARD_CALL_TO_ARMS]);
    let coord = HexCoord::new(0, 0);
    place_player_on_site_for(&mut state, 0, coord, SiteType::Maze);

    let unit_a = make_unit("unit_a", UNIT_PEASANTS, 1, false);
    let unit_b = make_unit("unit_b", UNIT_FORESTERS, 1, false);
    state.players[0].units.push(unit_a);
    state.players[0].units.push(unit_b);
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(UnitInstanceId::from("unit_b"));
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: UnitInstanceId::from("unit_b"),
        is_used_this_round: false,
    });
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST)];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EnterSite));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(c.resolution, ChoiceResolution::MazeUnitSelect { .. })
    ));

    // Choose Unit A (index 1: index 0 = None, index 1 = unit_a, index 2 = unit_b).
    resolve_choice(&mut state, &mut undo, 1);
    let entry = state.players[0].maze_entry.as_ref().unwrap();
    assert_eq!(
        entry.chosen_unit_instance_id.as_ref().map(|id| id.as_str()),
        Some("unit_a")
    );

    // During Move-spending: unit_a is activatable / banner-assignable, unit_b is locked out.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_a"
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_b"
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::AssignBanner { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_b"
    )));

    // unit_eligibility gate blocks unit_b and allows unit_a.
    assert!(crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
        &state, 0, "unit_a"
    ));
    assert!(!crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
        &state, 0, "unit_b"
    ));

    // Spend March to commit Short path.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EnterMazePath { path: MazePath::Short })
    });

    // Advance to Block phase to verify UseBannerFear and CallToArms are blocked for unit_b.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::Block);
    assert!(!crate::combat_resolution::is_unit_allowed_in_combat(
        combat,
        &state.players[0],
        "unit_b"
    ));
    assert!(crate::combat_resolution::is_unit_allowed_in_combat(
        combat,
        &state.players[0],
        "unit_a"
    ));
    let block_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!block_legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseBannerFear { unit_instance_id, .. } if unit_instance_id.as_str() == "unit_b"
    )));
    assert!(crate::legal_actions::units::unit_combat_base_gate(&state, 0, combat, None).is_err());

    // Now verify choosing 0 units (None) blocks even Bonds of Loyalty.
    let mut state_zero = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site_for(&mut state_zero, 0, coord, SiteType::Maze);
    let mut bonds_unit = make_unit("bonds_u", UNIT_FORESTERS, 1, false);
    bonds_unit.state = UnitState::Ready;
    state_zero.players[0].units.push(bonds_unit);
    state_zero.players[0].bonds_of_loyalty_unit_instance_id =
        Some(UnitInstanceId::from("bonds_u"));
    let mut undo_zero = UndoStack::new();
    apply_enumerated(&mut state_zero, &mut undo_zero, |a| {
        matches!(a, LegalAction::EnterSite)
    });
    resolve_choice(&mut state_zero, &mut undo_zero, 0); // choose None
    apply_enumerated(&mut state_zero, &mut undo_zero, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated(&mut state_zero, &mut undo_zero, |a| {
        matches!(a, LegalAction::EnterMazePath { path: MazePath::Short })
    });
    let zero_combat = state_zero.combat.as_ref().unwrap();
    assert!(!zero_combat.units_allowed);
    assert!(!crate::combat_resolution::is_unit_allowed_in_combat(
        zero_combat,
        &state_zero.players[0],
        "bonds_u"
    ));
}

#[test]
fn labyrinth_partial_conquest_crystal_choice_overflow_aa_reward_and_failure_discard() {
    let mut state = create_two_player_game(77, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let coord = HexCoord::new(0, 0);
    place_player_on_site_for(&mut state, 0, coord, SiteType::Labyrinth);
    place_player_on_site_for(&mut state, 1, HexCoord::new(1, 0), SiteType::Labyrinth);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].crystals.red = crate::mana::MAX_CRYSTALS_PER_COLOR;
    state.offers.advanced_actions = vec![CardId::from(CARD_MARCH)];
    state.decks.advanced_action_deck.clear();
    let red_before = state.enemy_tokens.red_draw.len();

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EnterSite));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EnterMazePath { path: MazePath::Short })
    });
    assert_eq!(state.enemy_tokens.red_draw.len(), red_before - 1);

    // Defeat the enemy and finish combat.
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));

    // Enemy token discarded, shield placed on Short, site NOT yet conquered (1/3).
    assert_eq!(state.enemy_tokens.red_discard.len(), 1);
    assert!(state.map.hexes[&coord.key()].enemies.is_empty());
    assert_eq!(
        state.map.maze_path_shields[&coord.key()].get(&MazePath::Short),
        Some(&state.players[0].id)
    );
    assert_eq!(state.map.hexes[&coord.key()].shield_tokens, vec![state.players[0].id.clone()]);
    assert!(!state.map.hexes[&coord.key()].site.as_ref().unwrap().is_conquered);
    assert!(state.players[0].pending.active.is_none());

    // Combat rewards wait until EndTurn.
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

    // First reward is CrystalChoice(2): pick Red (overflows to mana token) then Blue (crystal).
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::CrystalChoice { remaining: 2 })
    ));
    let client_view = crate::client_state::to_client_state(&state, &state.players[0].id);
    assert_eq!(
        client_view.players[0].pending.as_ref().map(|p| p.kind.as_str()),
        Some("crystal_choice")
    );
    assert_eq!(
        client_view.players[0].pending.as_ref().map(|p| p.label.as_str()),
        Some("Choose crystal color (2 remaining)")
    );
    let hex_view = &client_view.map.hexes[&coord.key()];
    assert_eq!(
        hex_view.site.as_ref().unwrap().maze_paths.get(&MazePath::Short),
        Some(&state.players[0].id)
    );

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Red })
    });
    assert_eq!(state.players[0].crystals.red, crate::mana::MAX_CRYSTALS_PER_COLOR);
    assert!(state.players[0]
        .pure_mana
        .iter()
        .any(|t| t.color == ManaColor::Red));
    let client_view_after_first = crate::client_state::to_client_state(&state, &state.players[0].id);
    assert_eq!(
        client_view_after_first.players[0].pending.as_ref().map(|p| p.kind.as_str()),
        Some("crystal_choice")
    );
    assert_eq!(
        client_view_after_first.players[0].pending.as_ref().map(|p| p.label.as_str()),
        Some("Choose crystal color (1 remaining)")
    );
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Blue })
    });
    assert_eq!(state.players[0].crystals.blue, 1);

    // Second reward promoted from Labyrinth Short path: 1 Advanced Action.
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::AdvancedAction { count: 1 },
            ..
        })
    ));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::SelectReward { .. })
    });
    assert!(state.players[0].pending.active.is_none());

    // Greatest Adventurer scores +2 base points for Player 0's shield on the Labyrinth.
    state.scenario_config.scoring_config = Some(mk_types::scoring::ScenarioScoringConfig {
        base_score_mode: mk_types::scoring::BaseScoreMode::IndividualFame,
        achievements: mk_types::scoring::AchievementsConfig {
            enabled: true,
            mode: mk_types::scoring::AchievementMode::Competitive,
            overrides: std::collections::BTreeMap::new(),
        },
        modules: vec![],
    });
    let final_scores = crate::scoring::calculate_final_scores(&state);
    let ga_score = final_scores.player_results[0]
        .achievements
        .as_ref()
        .and_then(|a| {
            a.category_scores
                .iter()
                .find(|c| c.category == mk_types::scoring::AchievementCategory::GreatestAdventurer)
        })
        .map(|c| c.base_points);
    assert_eq!(ga_score, Some(2));

    // Player 0 cannot re-enter this Labyrinth (already has a shield here).
    let p0_end = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(!p0_end.actions.contains(&LegalAction::EnterSite));

    // Player 1 CAN enter, and even with 3 fresh Move points, Short is blocked so
    // Medium/Long are unaffordable — AbandonMazeEntry must still be legal.
    state.current_player_index = 1;
    state.players[0].position = Some(HexCoord::new(1, 0));
    state.players[1].position = Some(coord);
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].maze_entry = Some(MazeEntryState {
        hex_coord: coord,
        site_type: SiteType::Labyrinth,
        chosen_unit_instance_id: None,
        baseline_move_points: 0,
    });
    state.players[1].move_points = 3;
    let p1_legal = crate::legal_actions::enumerate_legal_actions(&state, 1);
    assert!(!p1_legal
        .actions
        .contains(&LegalAction::EnterMazePath { path: MazePath::Short }));
    assert!(!p1_legal
        .actions
        .contains(&LegalAction::EnterMazePath { path: MazePath::Medium }));
    assert!(p1_legal.actions.contains(&LegalAction::AbandonMazeEntry));

    // Player 1 gains 4 fresh Move, enters Medium, fails to defeat the enemy -> enemy is still discarded!
    state.players[1].move_points = 4;
    let mut undo_p1 = UndoStack::new();
    apply_enumerated_for(&mut state, &mut undo_p1, 1, |a| {
        matches!(a, LegalAction::EnterMazePath { path: MazePath::Medium })
    });
    assert_eq!(state.enemy_tokens.red_draw.len(), red_before - 2);
    // Advance straight through combat without defeating the enemy.
    for _ in 0..4 {
        if state.combat.is_none() {
            break;
        }
        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo_p1);
        if legal.actions.contains(&LegalAction::EndCombatPhase) {
            apply_enumerated_for(&mut state, &mut undo_p1, 1, |a| {
                matches!(a, LegalAction::EndCombatPhase)
            });
        } else if let Some(assign) = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            .cloned()
        {
            apply_legal_action(&mut state, &mut undo_p1, 1, &assign, legal.epoch).unwrap();
        }
    }
    assert!(state.combat.is_none());
    assert_eq!(state.enemy_tokens.red_discard.len(), 2);
    assert!(state.map.hexes[&coord.key()].enemies.is_empty());
    assert!(!state.map.maze_path_shields[&coord.key()].contains_key(&MazePath::Medium));
    assert!(!state.map.hexes[&coord.key()].site.as_ref().unwrap().is_conquered);
}

#[test]
fn maze_marks_site_conquered_only_when_all_three_paths_have_shields() {
    let mut state = create_two_player_game(99, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let coord = HexCoord::new(0, 0);
    place_player_on_site_for(&mut state, 0, coord, SiteType::Maze);
    let key = coord.key();
    let shields = state.map.maze_path_shields.entry(key.clone()).or_default();
    shields.insert(MazePath::Short, state.players[0].id.clone());
    shields.insert(MazePath::Medium, state.players[1].id.clone());

    state.players[0].maze_entry = Some(MazeEntryState {
        hex_coord: coord,
        site_type: SiteType::Maze,
        chosen_unit_instance_id: None,
        baseline_move_points: 0,
    });
    state.players[0].move_points = 6;
    state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COURAGE)];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EnterMazePath { path: MazePath::Long })
    });
    assert!(!state.map.hexes[&key].site.as_ref().unwrap().is_conquered);
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));

    assert!(state.map.hexes[&key].site.as_ref().unwrap().is_conquered);
    assert_eq!(state.map.maze_path_shields[&key].len(), 3);
}

#[test]
fn empty_spell_or_aa_offer_skips_reward_without_hanging() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.spells.clear();
    state.offers.advanced_actions.clear();
    let mut undo = UndoStack::new();
    let coord = HexCoord::new(0, 0);
    place_player_on_site_for(&mut state, 0, coord, SiteType::Labyrinth);
    state.players[0].maze_entry = Some(MazeEntryState {
        hex_coord: coord,
        site_type: SiteType::Labyrinth,
        chosen_unit_instance_id: None,
        baseline_move_points: 0,
    });
    state.players[0].move_points = 4;

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::EnterMazePath { path: MazePath::Medium })
    });
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndCombatPhase));

    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.deferred.iter().any(|d| matches!(
        d,
        mk_types::pending::DeferredPending::Rewards(r) if !r.is_empty()
    )));
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.deferred.is_empty());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
}

#[test]
fn empty_enemy_pile_blocks_entering_maze_and_labyrinth() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = HexCoord::new(0, 0);
    place_player_on_site_for(&mut state, 0, coord, SiteType::Maze);
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();
    let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(!legal.actions.contains(&LegalAction::EnterSite));
}

#[test]
fn maze_entry_restricts_ready_all_heal_all_herbalist_ready_unit_and_healing() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = HexCoord::new(0, 0);
    place_player_on_site_for(&mut state, 0, coord, SiteType::Maze);

    // Chosen unit: ready, unwounded Herbalist (has ReadyUnit(2) + Heal(2)).
    let herbalist = make_unit("herb", UNIT_HERBALIST, 1, false);
    // Non-chosen unit: spent AND wounded Peasants.
    let mut blocked_unit = make_unit("blocked", UNIT_PEASANTS, 1, true);
    blocked_unit.state = UnitState::Spent;
    state.players[0].units.push(herbalist);
    state.players[0].units.push(blocked_unit);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Die,
        cannot_power_spells: false,
    });
    state.players[0].maze_entry = Some(MazeEntryState {
        hex_coord: coord,
        site_type: SiteType::Maze,
        chosen_unit_instance_id: Some(UnitInstanceId::from("herb")),
        baseline_move_points: 0,
    });

    // F1: ReadyAllUnits / HealAllUnits are unresolvable when only the blocked unit is spent/wounded.
    assert!(!crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::ReadyAllUnits
    ));
    assert!(!crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::HealAllUnits
    ));
    // And direct resolution must leave the blocked unit spent and wounded.
    let mut q_ready = crate::effect_queue::EffectQueue::new();
    q_ready.push(CardEffect::ReadyAllUnits, None);
    let _ = q_ready.drain(&mut state, 0);
    assert_eq!(state.players[0].units[1].state, UnitState::Spent);
    let mut q_heal = crate::effect_queue::EffectQueue::new();
    q_heal.push(CardEffect::HealAllUnits, None);
    let _ = q_heal.drain(&mut state, 0);
    assert!(state.players[0].units[1].wounded);

    // F3: GainHealing, ReadyUnit, HealUnit are unresolvable when only blocked_unit qualifies.
    assert!(!crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::GainHealing { amount: 1 }
    ));
    assert!(!crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::ReadyUnit { max_level: 2 }
    ));
    assert!(!crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::HealUnit { max_level: 2 }
    ));

    // F2 + F3: Herbalist ReadyUnit and Heal abilities must not be offered when only blocked_unit qualifies.
    let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
    let herbalist_def = mk_data::units::get_unit(UNIT_HERBALIST).unwrap();
    for (idx, slot) in herbalist_def.abilities.iter().enumerate() {
        if matches!(
            slot.ability,
            mk_data::units::UnitAbility::ReadyUnit { .. }
                | mk_data::units::UnitAbility::Heal { .. }
        ) {
            assert!(
                !legal.actions.contains(&LegalAction::ActivateUnit {
                    unit_instance_id: UnitInstanceId::from("herb"),
                    ability_index: idx,
                }),
                "Herbalist ability {idx} must not be usable targeting blocked unit"
            );
        }
    }

    // With a wound in hand, GainHealing and Herbalist Heal become usable again.
    state
        .players[0]
        .hand
        .push(CardId::from(mk_data::cards::CARD_WOUND));
    assert!(crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::GainHealing { amount: 1 }
    ));
    let legal_with_wound = crate::legal_actions::enumerate_legal_actions(&state, 0);
    let heal_idx = herbalist_def
        .abilities
        .iter()
        .position(|s| matches!(s.ability, mk_data::units::UnitAbility::Heal { .. }))
        .unwrap();
    assert!(legal_with_wound.actions.contains(&LegalAction::ActivateUnit {
        unit_instance_id: UnitInstanceId::from("herb"),
        ability_index: heal_idx,
    }));

    // If the chosen unit itself is wounded, HealAllUnits becomes resolvable and heals ONLY the chosen unit.
    state.players[0].hand.pop();
    state.players[0].units[0].wounded = true;
    assert!(crate::effect_queue::is_resolvable(
        &state,
        0,
        &CardEffect::HealAllUnits
    ));
    let mut q_heal_chosen = crate::effect_queue::EffectQueue::new();
    q_heal_chosen.push(CardEffect::HealAllUnits, None);
    let _ = q_heal_chosen.drain(&mut state, 0);
    assert!(!state.players[0].units[0].wounded);
    assert!(state.players[0].units[1].wounded);
}
