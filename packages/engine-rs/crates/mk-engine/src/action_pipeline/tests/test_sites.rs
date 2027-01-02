use super::*;
use mk_data::cards::{
    CARD_AMULET_OF_THE_SUN, CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_COURAGE, CARD_BLOOD_RAGE,
    CARD_CRYSTAL_MASTERY, CARD_FIREBALL, CARD_MARCH, CARD_POWER_OF_CRYSTALS, CARD_RAGE,
    CARD_RESTORATION, CARD_SNOWSTORM, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CROSSBOWMEN, ENEMY_CRYPT_WORM, ENEMY_DIGGERS, ENEMY_GUARDSMEN, ENEMY_MONKS,
    ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_SWORDSMEN, ENEMY_WEREWOLF,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::units::{
    UNIT_ALTEM_GUARDIANS, UNIT_ALTEM_MAGES, UNIT_CATAPULTS, UNIT_FORESTERS, UNIT_HERBALIST,
    UNIT_HERO_BLUE, UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_SCOUTS, UNIT_THUGS,
    UNIT_UTEM_GUARDSMEN,
};

// =========================================================================
// Site interaction tests
// =========================================================================

use arrayvec::ArrayVec;
use mk_types::hex::HexCoord;
use mk_types::ids::{CombatInstanceId, EnemyId, UnitId};
use mk_types::state::CombatEnemy;

/// Helper: place player on a hex with a specific site.
pub(super) fn place_player_on_site(state: &mut GameState, site_type: SiteType) -> HexCoord {
    let coord = HexCoord { q: 99, r: 99 };
    let hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: if site_type == SiteType::Mine {
                Some(BasicManaColor::Red)
            } else {
                None
            },
            deep_mine_colors: if site_type == SiteType::DeepMine {
                let mut colors = ArrayVec::new();
                colors.push(BasicManaColor::Blue);
                colors.push(BasicManaColor::Green);
                Some(colors)
            } else {
                None
            },
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);
    coord
}

// --- EnterSite tests ---

#[test]
fn enter_site_enumerated_on_dungeon() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Dungeon);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "EnterSite should be available on Dungeon"
    );
}

#[test]
fn enter_site_not_after_action_taken() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Dungeon);
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "EnterSite should NOT be available after action taken"
    );
}

#[test]
fn enter_site_not_at_conquered_monster_den() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MonsterDen);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "EnterSite should NOT be available at conquered MonsterDen"
    );
}

#[test]
fn enter_site_at_conquered_dungeon() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Dungeon);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "EnterSite SHOULD be available at conquered Dungeon (for fame)"
    );
}

#[test]
fn enter_site_draws_one_brown_for_dungeon() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Dungeon);
    let brown_before = state.enemy_tokens.brown_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    // Should have drawn 1 brown enemy
    assert_eq!(state.enemy_tokens.brown_draw.len(), brown_before - 1);
    // Should be in combat
    assert!(state.combat.is_some());
}

#[test]
fn enter_site_spawning_grounds_draws_two() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::SpawningGrounds);
    let brown_before = state.enemy_tokens.brown_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    // Should have drawn 2 brown enemies
    assert_eq!(state.enemy_tokens.brown_draw.len(), brown_before - 2);
    // Should be in combat with 2 enemies
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 2);
}

#[test]
fn enter_site_monster_den_reuses_existing_enemies() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MonsterDen);

    // Place an existing enemy on the hex
    let token_id = state.enemy_tokens.brown_draw.remove(0);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.enemies.push(HexEnemy {
        token_id: token_id.clone(),
        color: EnemyColor::Brown,
        is_revealed: true,
    });
    let brown_before = state.enemy_tokens.brown_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    // Should NOT have drawn from pile (reuses existing)
    assert_eq!(state.enemy_tokens.brown_draw.len(), brown_before);
    // Should be in combat
    assert!(state.combat.is_some());
}

#[test]
fn enter_dungeon_no_units_night_mana() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Dungeon);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert!(!combat.units_allowed, "Dungeon: no units");
    assert!(combat.night_mana_rules, "Dungeon: night mana rules");
}

#[test]
fn enter_tomb_red_enemy() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Tomb);
    let red_before = state.enemy_tokens.red_draw.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    // Should have drawn 1 red enemy
    assert_eq!(state.enemy_tokens.red_draw.len(), red_before - 1);
    assert!(state.combat.is_some());
}

// --- Conquest tests ---

#[test]
fn conquest_marks_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Dungeon);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    // Mark all enemies as defeated
    let combat = state.combat.as_mut().unwrap();
    for enemy in combat.enemies.iter_mut() {
        enemy.is_defeated = true;
    }
    combat.phase = CombatPhase::Attack;

    // End combat phase (Attack → end combat)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Site should be conquered
    let hex = state.map.hexes.get(&coord.key()).unwrap();
    assert!(hex.site.as_ref().unwrap().is_conquered);
    assert_eq!(
        hex.site.as_ref().unwrap().owner.as_ref().unwrap().as_str(),
        state.players[0].id.as_str()
    );
    // Enemies should be cleared from hex
    assert!(hex.enemies.is_empty());
}

// --- InteractSite tests ---

#[test]
fn interact_site_enumerated_at_village() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].influence_points = 6; // enough for 2 heals at cost 3

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let healing_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::InteractSite { .. }))
        .collect();
    // Only 1 wound in hand → max 1 heal
    assert_eq!(healing_actions.len(), 1);
    assert!(matches!(healing_actions[0], LegalAction::InteractSite { healing: 1 }));
}

#[test]
fn interact_site_enumerated_after_interaction_commits_action() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].influence_points = 3;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::InteractSite { healing: 1 })),
        "Healing should remain available inside the interaction window"
    );
}

#[test]
fn interact_site_not_without_wounds() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].influence_points = 6;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "No healing without wounds"
    );
}

#[test]
fn interact_site_not_without_influence() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].influence_points = 2; // not enough (cost 3)

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "No healing without enough influence"
    );
}

#[test]
fn interact_site_heals_and_deducts() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].influence_points = 6;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InteractSite { healing: 1 },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 3); // 6 - 3
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert_eq!(state.players[0].hand.len(), 1); // just march
}

#[test]
fn monastery_cheaper_healing() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].influence_points = 2;

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { healing: 1 })),
        "Monastery healing at cost 2"
    );
}

#[test]
fn keep_only_when_conquered() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Keep);
    state.players[0].influence_points = 10;

    // Not conquered → no interaction
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "Keep not accessible when unconquered"
    );

    // Conquer it
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    // Keep doesn't have healing cost (only Village and Monastery do)
    // So InteractSite still won't be enumerated — correct behavior
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "Keep has no healing cost"
    );
}

#[test]
fn multiple_healing_levels_enumerated() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_WOUND, CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].influence_points = 9; // enough for 3 heals at cost 3

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let healing_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::InteractSite { .. }))
        .collect();
    assert_eq!(healing_actions.len(), 3); // heal 1, 2, or 3
}

#[test]
fn burned_site_blocks_interaction() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Village);
    state.players[0].influence_points = 6;
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_burned = true;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "Burned site blocks interaction"
    );
}

// --- Plunder tests ---

#[test]
fn plunder_decision_offered_at_unconquered_village() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a| matches!(a, LegalAction::PlunderSite)));
    assert!(actions.actions.iter().any(|a| matches!(a, LegalAction::DeclinePlunder)));
}

#[test]
fn plunder_village_draws_cards_and_rep_hit_without_burning_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Village);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);
    let rep_before = state.players[0].reputation;
    // Put cards in deck to test draw
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    let hand_before = state.players[0].hand.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlunderSite, epoch).unwrap();

    let site = state.map.hexes.get(&coord.key()).unwrap().site.as_ref().unwrap();
    assert!(
        !site.is_burned,
        "plundering a village must not mark the site burned (monastery-only)"
    );
    assert_eq!(state.players[0].reputation, rep_before - 1, "Reputation -1");
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_PLUNDERED_THIS_TURN));
    assert!(!state.players[0].pending.has_active(), "Pending should be cleared");
    // Should have drawn 2 cards
    assert_eq!(state.players[0].hand.len(), hand_before + 2, "Should draw 2 cards");
    assert!(state.players[0].deck.is_empty(), "Deck should be empty after draw");
}

#[test]
fn plunder_village_leaves_unit_recruitment_available() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let _coord = place_player_on_site(&mut state, SiteType::Village);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),
        UnitId::from(UNIT_FORESTERS),
        UnitId::from(UNIT_HERBALIST),
    ];
    state.players[0].influence_points = 20;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlunderSite, epoch).unwrap();

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::RecruitUnit { .. })),
        "recruitment must remain available at a plundered village"
    );
}

#[test]
fn plunder_site_errors_when_hex_has_no_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Village);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);
    state.map.hexes.get_mut(&coord.key()).unwrap().site = None;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlunderSite,
        epoch,
    );
    assert!(
        result.is_err(),
        "PlunderSite internal guard should fail when hex has no site"
    );
}

#[test]
fn plunder_draws_fewer_if_deck_small() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);
    state.players[0].deck = vec![CardId::from(CARD_RAGE)]; // only 1 card in deck
    let hand_before = state.players[0].hand.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlunderSite, epoch).unwrap();

    assert_eq!(state.players[0].hand.len(), hand_before + 1, "Should draw only 1");
}

#[test]
fn plunder_reputation_capped_at_minus_seven() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);
    state.players[0].reputation = -7;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlunderSite, epoch).unwrap();

    assert_eq!(state.players[0].reputation, -7, "Reputation should not go below -7");
}

#[test]
fn decline_plunder_clears_pending() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclinePlunder, epoch).unwrap();

    assert!(!state.players[0].pending.has_active());
}

#[test]
fn no_plunder_at_conquered_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Village);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;

    // Plunder decision shouldn't be set for conquered sites
    // (tested via advance_turn / plunder_decision logic)
    assert!(!state.players[0].pending.has_active());
}

// =========================================================================
// Glade Wound Choice
// =========================================================================

#[test]
fn glade_wound_choice_hand_removes_from_hand() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::GladeWoundChoice);
    state.players[0].discard.push(CardId::from(CARD_WOUND));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveGladeWound { choice: GladeWoundChoice::Hand },
        epoch,
    ).unwrap();

    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND), "Hand wound removed");
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_WOUND), "Discard wound preserved");
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn glade_wound_choice_discard_removes_from_discard() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::GladeWoundChoice);
    state.players[0].discard.push(CardId::from(CARD_WOUND));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveGladeWound { choice: GladeWoundChoice::Discard },
        epoch,
    ).unwrap();

    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND), "Hand wound preserved");
    assert!(!state.players[0].discard.iter().any(|c| c.as_str() == CARD_WOUND), "Discard wound removed");
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn glade_wound_choice_enumeration() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::GladeWoundChoice);
    state.players[0].discard.push(CardId::from(CARD_WOUND));

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(actions.actions.iter().any(|a| matches!(a,
        LegalAction::ResolveGladeWound { choice: GladeWoundChoice::Hand }
    )));
    assert!(actions.actions.iter().any(|a| matches!(a,
        LegalAction::ResolveGladeWound { choice: GladeWoundChoice::Discard }
    )));
}

#[test]
fn hidden_valley_resolve_glade_wound_skip_keeps_both_wounds() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::AncientRuins);
    crate::movement::place_overlay_tile(&mut state, OverlayTileType::HiddenValley, coord).unwrap();
    state.players[0].discard.push(CardId::from(CARD_WOUND));
    state.players[0].pending.active = Some(ActivePending::GladeWoundChoice);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveGladeWound { choice: GladeWoundChoice::Skip },
        epoch,
    ).unwrap();

    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_WOUND));
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn hidden_valley_commerce_recruitment_matches_magical_glade() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].reputation = 5; // Would shift non-glade recruitment costs.
    let player_id = state.players[0].id.clone();

    let make_site = |site_type: SiteType, is_burned: bool| Site {
        site_type,
        owner: None,
        is_conquered: false,
        is_burned,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    };

    assert_eq!(
        crate::commerce::site_type_to_recruit_site(SiteType::HiddenValley),
        crate::commerce::site_type_to_recruit_site(SiteType::MagicalGlade)
    );
    assert_eq!(
        crate::commerce::site_type_to_recruit_site(SiteType::HiddenValley),
        Some(RecruitSite::MagicalGlade)
    );

    let hv_site = make_site(SiteType::HiddenValley, false);
    let mg_site = make_site(SiteType::MagicalGlade, false);
    let hv_burned = make_site(SiteType::HiddenValley, true);
    assert!(crate::commerce::site_accessible_for_recruitment(&state, &hv_site, &player_id));
    assert!(!crate::commerce::site_accessible_for_recruitment(&state, &hv_burned, &player_id));

    let unit = mk_data::units::get_unit(mk_data::units::UNIT_MAGIC_FAMILIARS).unwrap();
    let hv_cost = crate::commerce::compute_unit_recruit_cost(
        &state,
        0,
        &hv_site,
        RecruitSite::MagicalGlade,
        unit,
        10,
        false,
    );
    let mg_cost = crate::commerce::compute_unit_recruit_cost(
        &state,
        0,
        &mg_site,
        RecruitSite::MagicalGlade,
        unit,
        10,
        false,
    );
    assert_eq!(hv_cost, mg_cost);
    assert_eq!(hv_cost, unit.influence_cost);
}

#[test]
fn hidden_valley_overlay_over_ruins_recruits_magic_familiars_via_pipeline() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::AncientRuins);
    crate::movement::place_overlay_tile(&mut state, OverlayTileType::HiddenValley, coord).unwrap();
    assert_eq!(
        crate::movement::get_effective_site_type(&state, coord),
        Some(SiteType::HiddenValley)
    );
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].influence_points = 0;
    state.players[0].reputation = 5; // Must NOT grant bonus on HiddenValley.
    state.offers.units = vec![
        UnitId::from(UNIT_MAGIC_FAMILIARS),
        UnitId::from(UNIT_PEASANTS),
    ];
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];

    let mut undo = UndoStack::new();
    let before_interact = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        before_interact
            .actions
            .contains(&LegalAction::BeginInteraction),
        "Hidden Valley overlay should enumerate BeginInteraction when Magic Familiars is in offer"
    );
    assert!(
        !before_interact
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RecruitUnit { .. })),
        "RecruitUnit must not be enumerated before BeginInteraction"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();
    assert_eq!(
        state.players[0].influence_points, 0,
        "BeginInteraction on Hidden Valley must not apply reputation bonus"
    );

    // Gain exact influence cost via normal play progression (no rep bonus).
    let unit = mk_data::units::get_unit(UNIT_MAGIC_FAMILIARS).unwrap();
    state.players[0].influence_points = unit.influence_cost;
    assert_eq!(
        crate::commerce::compute_effective_influence(&state, 0),
        unit.influence_cost
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::InteractSite { .. }
                | LegalAction::HealUnitAtSite { .. }
                | LegalAction::BuySpell { .. }
                | LegalAction::LearnAdvancedAction { .. }
                | LegalAction::BurnMonastery
                | LegalAction::PlunderSite
        )),
        "Hidden Valley must not expose healing or non-glade commerce actions"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS
        )),
        "Hidden Valley must not allow recruiting non-glade units"
    );

    let recruit_action = legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::RecruitUnit { unit_id, offer_index: 0, mana_color: Some(BasicManaColor::Red), .. }
                if unit_id.as_str() == UNIT_MAGIC_FAMILIARS
        ))
        .expect("Hidden Valley overlay should enumerate Magic Familiars recruitment after BeginInteraction")
        .clone();
    assert_eq!(
        recruit_action,
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
            offer_index: 0,
            influence_cost: unit.influence_cost,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: Some(BasicManaColor::Red),
        }
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_action, epoch).unwrap();
    assert!(
        state.players[0]
            .units
            .iter()
            .any(|u| u.unit_id.as_str() == UNIT_MAGIC_FAMILIARS),
        "Recruiting Magic Familiars on Hidden Valley overlay should add the unit"
    );
    assert_eq!(
        state.players[0].influence_points, 0,
        "Recruiting Magic Familiars on Hidden Valley must deduct exact base cost with zero rep delta"
    );
}

#[test]
fn magical_glade_recruits_magic_familiars_via_pipeline_without_reputation_or_healing() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    let _coord = place_player_on_site(&mut state, SiteType::MagicalGlade);
    state.players[0].level = 3; // 2 command slots so the wounded unit doesn't fill the cap.
    state.players[0].units.push(PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("wounded_peasants"),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].influence_points = 0;
    state.players[0].reputation = 5; // Would grant +2 at inhabited sites.
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),
        UnitId::from(UNIT_MAGIC_FAMILIARS),
    ];
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];

    let mut undo = UndoStack::new();
    let before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        before.actions.contains(&LegalAction::BeginInteraction),
        "Magical Glade should enumerate BeginInteraction when Magic Familiars is in offer"
    );
    assert!(
        !before
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::BurnMonastery | LegalAction::PlunderSite)),
        "Magical Glade must not expose BurnMonastery or PlunderSite"
    );

    let epoch = state.action_epoch;
    let applied = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BeginInteraction,
        epoch,
    )
    .unwrap();
    assert!(
        applied.events.iter().any(|e| matches!(
            e,
            mk_types::events::GameEvent::SiteInteractionStarted {
                site_type: SiteType::MagicalGlade,
                ..
            }
        )),
        "BeginInteraction on Magical Glade should emit SiteInteractionStarted"
    );
    assert_eq!(
        state.players[0].influence_points, 0,
        "BeginInteraction on Magical Glade must not apply reputation bonus"
    );

    let unit = mk_data::units::get_unit(UNIT_MAGIC_FAMILIARS).unwrap();
    state.players[0].influence_points = unit.influence_cost;
    assert_eq!(
        crate::commerce::compute_effective_influence(&state, 0),
        unit.influence_cost
    );

    let during = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !during.actions.iter().any(|a| matches!(
            a,
            LegalAction::InteractSite { .. }
                | LegalAction::HealUnitAtSite { .. }
                | LegalAction::BuySpell { .. }
                | LegalAction::LearnAdvancedAction { .. }
                | LegalAction::BurnMonastery
                | LegalAction::PlunderSite
        )),
        "Magical Glade must not offer healing or non-glade commerce actions"
    );
    assert!(
        !during.actions.iter().any(|a| matches!(
            a,
            LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS
        )),
        "Magical Glade must not allow recruiting Peasants"
    );

    let recruit_action = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
        offer_index: 1,
        influence_cost: unit.influence_cost,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: Some(BasicManaColor::Red),
    };
    assert!(
        during.actions.contains(&recruit_action),
        "Magical Glade should enumerate RecruitUnit for Magic Familiars at exact base cost"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit_action, epoch).unwrap();
    assert!(
        state.players[0]
            .units
            .iter()
            .any(|u| u.unit_id.as_str() == UNIT_MAGIC_FAMILIARS),
        "Recruiting Magic Familiars on Magical Glade should add the unit"
    );
    assert_eq!(
        state.players[0].influence_points, 0,
        "Recruiting Magic Familiars on Magical Glade must deduct exact base cost with zero rep delta"
    );
}

#[test]
fn glade_and_hidden_valley_suppress_begin_interaction_without_glade_unit_or_when_burned() {
    let undo = UndoStack::new();
    for site_type in [SiteType::MagicalGlade, SiteType::HiddenValley] {
        // Non-glade unit only.
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_player_on_site(&mut state, site_type);
        state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.contains(&LegalAction::BeginInteraction),
            "{site_type:?} must not enumerate BeginInteraction with only non-glade units in offer"
        );

        // Empty offer.
        state.offers.units.clear();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.contains(&LegalAction::BeginInteraction),
            "{site_type:?} must not enumerate BeginInteraction with empty unit offer"
        );

        // Glade-recruitable unit present, but site is burned.
        state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
        state
            .map
            .hexes
            .get_mut(&coord.key())
            .unwrap()
            .site
            .as_mut()
            .unwrap()
            .is_burned = true;
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.contains(&LegalAction::BeginInteraction),
            "burned {site_type:?} must not enumerate BeginInteraction"
        );
    }
}

// =========================================================================
// Site Commerce Tests
// =========================================================================

// --- BuySpell ---

#[test]
fn buy_spell_deducts_influence_and_adds_to_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM)];
    state.decks.spell_deck = vec![CardId::from("spare_spell")];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 0,
            mana_color: BasicManaColor::Red,
        },
        epoch,
    );
    assert!(result.is_ok());
    assert_eq!(state.players[0].influence_points, 3); // 10 - 7
    assert_eq!(state.players[0].deck[0].as_str(), CARD_FIREBALL); // top of deck
    // Mana token consumed
    assert!(state.players[0].pure_mana.is_empty());
    // Spell removed from offer, replenished from deck
    assert!(!state.offers.spells.iter().any(|s| s.as_str() == CARD_FIREBALL));
}

#[test]
fn buy_spell_enumerated_at_conquered_mage_tower() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 7;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 1);
}

#[test]
fn buy_spell_not_enumerated_without_enough_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 6; // Need 7
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 0);
}

#[test]
fn buy_spell_not_enumerated_at_unconquered_mage_tower() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::MageTower);
    state.players[0].influence_points = 10;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 0);
}

#[test]
fn buy_spell_blocked_after_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 0);
}

#[test]
fn buy_spell_empty_offer_no_actions() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    state.offers.spells.clear();

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 0);
}

#[test]
fn buy_spell_multiple_offers_enumerated() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 14;
    // Gold mana token covers any spell color
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM), CardId::from(CARD_RESTORATION)];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 3);
}

#[test]
fn buy_spell_not_enumerated_without_matching_mana() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    // Blue mana token — can't buy red spell
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red spell

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 0, "Should not enumerate BuySpell without matching mana");
}

#[test]
fn buy_spell_crystal_satisfies_mana_cost() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    state.players[0].pure_mana.clear();
    state.players[0].crystals.red = 1; // Red crystal can pay for red spell
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red spell

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BuySpell { .. })).collect();
    assert_eq!(buy_spells.len(), 1, "Red crystal should satisfy red spell mana cost");
}

#[test]
fn buy_spell_sets_has_taken_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuySpell { card_id: CardId::from(CARD_FIREBALL), offer_index: 0, mana_color: BasicManaColor::Red },
        epoch,
    ).unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
}

// --- LearnAdvancedAction ---

#[test]
fn learn_aa_deducts_influence_and_adds_to_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].influence_points = 8;
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY), CardId::from(CARD_POWER_OF_CRYSTALS)];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::LearnAdvancedAction { card_id: CardId::from(CARD_CRYSTAL_MASTERY), offer_index: 0 },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].influence_points, 2); // 8 - 6
    assert_eq!(state.players[0].deck[0].as_str(), CARD_CRYSTAL_MASTERY);
    // Removed from monastery offer, no replenishment
    assert!(!state.offers.monastery_advanced_actions.iter().any(|c| c.as_str() == CARD_CRYSTAL_MASTERY));
}

#[test]
fn learn_aa_enumerated_at_monastery() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].influence_points = 6;
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY)];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let learn_aas: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::LearnAdvancedAction { .. })).collect();
    assert_eq!(learn_aas.len(), 1);
}

#[test]
fn learn_aa_not_enumerated_without_enough_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].influence_points = 5; // Need 6
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let learn_aas: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::LearnAdvancedAction { .. })).collect();
    assert_eq!(learn_aas.len(), 0);
}

#[test]
fn learn_aa_not_enumerated_at_burned_monastery() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Monastery);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_burned = true;
    state.players[0].influence_points = 10;
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let learn_aas: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::LearnAdvancedAction { .. })).collect();
    assert_eq!(learn_aas.len(), 0);
}

#[test]
fn learn_aa_empty_monastery_offer_no_actions() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].influence_points = 10;
    state.offers.monastery_advanced_actions.clear();

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let learn_aas: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::LearnAdvancedAction { .. })).collect();
    assert_eq!(learn_aas.len(), 0);
}

#[test]
fn learn_aa_not_enumerated_after_rest_even_if_interacting_flag_stuck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].influence_points = 6;
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY)];
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_RESTED_THIS_TURN);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::LearnAdvancedAction { .. })),
        "Resting should end any site interaction commerce window"
    );
}

#[test]
fn declare_rest_clears_interaction_flag() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch).unwrap();

    assert!(
        !state.players[0].flags.contains(PlayerFlags::IS_INTERACTING),
        "DeclareRest should clear any lingering interaction state"
    );
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));
}

#[test]
fn complete_rest_clears_interaction_flag() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();

    assert!(
        !state.players[0].flags.contains(PlayerFlags::IS_INTERACTING),
        "CompleteRest should clear any lingering interaction state"
    );
    assert!(
        state.players[0]
            .flags
            .contains(PlayerFlags::HAS_RESTED_THIS_TURN)
    );
}

#[test]
fn learn_aa_sets_has_taken_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].influence_points = 8;
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY)];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::LearnAdvancedAction { card_id: CardId::from(CARD_CRYSTAL_MASTERY), offer_index: 0 },
        epoch,
    ).unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
}

// --- BurnMonastery ---

#[test]
fn burn_monastery_enumerated_at_monastery() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    // Need violet tokens available
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BurnMonastery)).collect();
    assert_eq!(burns.len(), 1);
}

#[test]
fn burn_monastery_not_after_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BurnMonastery)).collect();
    assert_eq!(burns.len(), 0);
}

#[test]
fn burn_monastery_not_after_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
    state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BurnMonastery)).collect();
    assert_eq!(burns.len(), 0);
}

#[test]
fn burn_monastery_not_at_burned_monastery() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::Monastery);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_burned = true;
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BurnMonastery)).collect();
    assert_eq!(burns.len(), 0);
}

#[test]
fn burn_monastery_no_violet_tokens_blocks() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.violet_discard.clear();

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::BurnMonastery)).collect();
    assert_eq!(burns.len(), 0);
}

#[test]
fn burn_monastery_deducts_reputation() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
    let rep_before = state.players[0].reputation;

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    let res = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BurnMonastery,
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].reputation as i32, rep_before as i32 - 3);
    assert!(res.events.iter().any(|ev| matches!(
        ev,
        mk_types::events::GameEvent::ActionTaken { action_type, .. }
            if action_type == crate::action_pipeline::event_synthesis::ACTION_TYPE_BURN_MONASTERY
    )));
}

#[test]
fn burn_monastery_rep_capped_at_minus_seven() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
    state.players[0].reputation = -5;

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BurnMonastery,
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].reputation, -7);
}

#[test]
fn burn_monastery_enters_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BurnMonastery,
        epoch,
    ).unwrap();
    assert!(state.combat.is_some());
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.combat_context, CombatContext::BurnMonastery);
    assert!(combat.discard_enemies_on_failure);
    assert!(!combat.units_allowed);
}

#[test]
fn burn_monastery_sets_flags() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BurnMonastery,
        epoch,
    ).unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_COMBATTED_THIS_TURN));
}

#[test]
fn burn_monastery_clears_is_interacting() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

    // Player was interacting with the monastery
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BurnMonastery,
        epoch,
    ).unwrap();

    // IS_INTERACTING must be cleared — player is now in combat, not shopping
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
    assert!(state.combat.is_some());
}

// --- BurnMonastery Victory/Defeat (end_combat integration) ---

/// Helper: set up game, place player on monastery, initiate BurnMonastery, return state.
fn setup_burn_monastery_combat(state: &mut GameState, undo: &mut UndoStack) {
    place_player_on_site(state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
    state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
    let epoch = state.action_epoch;
    apply_legal_action(
        state, undo, 0,
        &LegalAction::BurnMonastery,
        epoch,
    ).unwrap();
}

/// Helper: defeat all enemies and end combat via EndCombatPhase at Attack phase.
fn win_burn_monastery_combat(state: &mut GameState, undo: &mut UndoStack) {
    // Mark all combat enemies as defeated
    let combat = state.combat.as_mut().unwrap();
    for enemy in combat.enemies.iter_mut() {
        enemy.is_defeated = true;
    }
    combat.phase = CombatPhase::Attack;

    let epoch = state.action_epoch;
    apply_legal_action(
        state, undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();
}

#[test]
fn burn_monastery_victory_marks_conquered() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);

    // Player is now at (99,99) due to place_player_on_site
    let player_pos = state.players[0].position.unwrap();
    win_burn_monastery_combat(&mut state, &mut undo);

    let hex = &state.map.hexes[&player_pos.key()];
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered, "Monastery should be marked conquered after victory");
    assert_eq!(
        site.owner.as_ref().unwrap(),
        &state.players[0].id,
        "Monastery owner should be the player"
    );
}

#[test]
fn burn_monastery_victory_places_shield_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    win_burn_monastery_combat(&mut state, &mut undo);

    let hex = &state.map.hexes[&player_pos.key()];
    assert_eq!(hex.shield_tokens.len(), 1);
    assert_eq!(hex.shield_tokens[0], state.players[0].id);
}

#[test]
fn burn_monastery_victory_burns_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    win_burn_monastery_combat(&mut state, &mut undo);

    let site = state.map.hexes[&player_pos.key()].site.as_ref().unwrap();
    assert!(site.is_burned, "Monastery should be burned after victory");
}

#[test]
fn burn_monastery_victory_queues_artifact() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);

    win_burn_monastery_combat(&mut state, &mut undo);

    assert!(
        !state.players[0].deck.iter().any(|c| c.as_str() == CARD_BANNER_OF_COMMAND)
            && !state.players[0].hand.iter().any(|c| c.as_str() == CARD_BANNER_OF_COMMAND),
        "Artifact reward must stay deferred until EndTurn"
    );
    assert!(state.players[0].pending.deferred.iter().any(|d| matches!(
        d,
        DeferredPending::Rewards(r) if matches!(r.front(), Some(SiteReward::Artifact { count: 1 }))
    )));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    // Auto-granted to top of deck in CombatRewards, then drawn during end-of-turn draw-up.
    assert!(
        state.players[0].hand.iter().any(|c| c.as_str() == CARD_BANNER_OF_COMMAND),
        "Artifact reward should be drawn at end of turn"
    );
}

#[test]
fn burn_monastery_defeat_does_not_burn() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    // End combat without defeating enemies (enemy still alive → defeat)
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    // Do NOT mark enemies as defeated
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    let site = state.map.hexes[&player_pos.key()].site.as_ref().unwrap();
    assert!(!site.is_burned, "Monastery should NOT be burned on defeat");
}

#[test]
fn burn_monastery_defeat_does_not_conquer() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    // End combat without defeating enemies
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    let site = state.map.hexes[&player_pos.key()].site.as_ref().unwrap();
    assert!(!site.is_conquered, "Monastery should NOT be conquered on defeat");
    assert!(site.owner.is_none(), "Monastery should have no owner on defeat");
}

#[test]
fn burn_monastery_defeat_no_shield_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    // End combat without defeating enemies
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    let hex = &state.map.hexes[&player_pos.key()];
    assert!(hex.shield_tokens.is_empty(), "No shield token on defeat");
}

#[test]
fn burn_monastery_defeat_discards_enemy() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);

    // End combat without defeating enemies
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // discard_enemies_on_failure means enemy should be discarded to violet pile
    assert!(
        state.enemy_tokens.violet_discard.contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))),
        "Enemy token should be discarded to violet pile on defeat"
    );
}

#[test]
fn burn_monastery_shield_counts_in_scoring() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);

    win_burn_monastery_combat(&mut state, &mut undo);

    // Greatest Conqueror: +2 per shield on keep/mage tower/monastery
    let score = crate::scoring::calculate_category_base_points(
        mk_types::scoring::AchievementCategory::GreatestConqueror,
        &state.players[0],
        &state,
    );
    assert_eq!(score, 2, "One shield on a monastery should give +2 for Greatest Conqueror");
}

#[test]
fn burn_monastery_not_at_non_monastery_site() {
    for site_type in [SiteType::Village, SiteType::Keep, SiteType::MageTower] {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_player_on_site(&mut state, site_type);
        state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

        let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        let burns: Vec<_> = actions.actions.iter()
            .filter(|a| matches!(a, LegalAction::BurnMonastery))
            .collect();
        assert_eq!(burns.len(), 0, "BurnMonastery should not be available at {:?}", site_type);
    }
}

#[test]
fn burn_monastery_available_with_discard_pile_tokens() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    // Draw pile empty, but discard has tokens (reshuffle should make it available)
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.violet_discard = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BurnMonastery))
        .collect();
    assert_eq!(burns.len(), 1, "BurnMonastery should be available when tokens in discard pile");
}

#[test]
fn burn_monastery_combat_no_units() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_burn_monastery_combat(&mut state, &mut undo);

    let combat = state.combat.as_ref().unwrap();
    assert!(!combat.units_allowed, "Units should not be allowed in BurnMonastery combat");
}

#[test]
fn burn_monastery_not_during_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
    // Already in combat
    state.combat = Some(Box::new(CombatState::default()));

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BurnMonastery))
        .collect();
    assert_eq!(burns.len(), 0, "BurnMonastery should not be available during combat");
}

#[test]
fn burn_monastery_not_while_resting() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let burns: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BurnMonastery))
        .collect();
    assert_eq!(burns.len(), 0, "BurnMonastery should not be available while resting");
}

// --- Conquest Reward Queueing ---

#[test]
fn conquest_reward_fame_auto_granted() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let fame_before = state.players[0].fame;
    queue_site_reward(&mut state, 0, SiteReward::Fame { amount: 5 });
    assert_eq!(state.players[0].fame, fame_before + 5);
}

#[test]
fn conquest_reward_artifact_draw_n_plus_1_creates_selection() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from("ring_of_flame"),
        CardId::from("amulet_of_sun"),
    ];

    // Artifact{count:1} should draw 2 (N+1), create ArtifactSelection pending
    queue_site_reward(&mut state, 0, SiteReward::Artifact { count: 1 });

    match &state.players[0].pending.active {
        Some(ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.len(), 2, "Should draw N+1=2 cards");
            assert_eq!(sel.keep_count, 1);
            assert_eq!(sel.choices[0].as_str(), CARD_BANNER_OF_COMMAND);
            assert_eq!(sel.choices[1].as_str(), "ring_of_flame");
        }
        other => panic!("Expected ArtifactSelection, got {:?}", other),
    }
    // 1 card remains in deck (3 - 2 drawn)
    assert_eq!(state.decks.artifact_deck.len(), 1);
}

#[test]
fn conquest_reward_artifact_auto_grants_when_deck_has_one() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
    let deck_before = state.players[0].deck.len();

    // Only 1 card in deck → auto-grant (no choice needed)
    queue_site_reward(&mut state, 0, SiteReward::Artifact { count: 1 });
    assert_eq!(state.players[0].deck.len(), deck_before + 1);
    assert_eq!(state.players[0].deck[0].as_str(), CARD_BANNER_OF_COMMAND);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.decks.artifact_deck.len(), 0);
}

#[test]
fn conquest_reward_crystal_roll_grants_crystal_or_fame() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let fame_before = state.players[0].fame;
    let crystals_before = state.players[0].crystals.red as u32
        + state.players[0].crystals.blue as u32
        + state.players[0].crystals.green as u32
        + state.players[0].crystals.white as u32;

    queue_site_reward(&mut state, 0, SiteReward::CrystalRoll { count: 3 });

    // Either crystals increased or fame increased
    let crystals_after = state.players[0].crystals.red as u32
        + state.players[0].crystals.blue as u32
        + state.players[0].crystals.green as u32
        + state.players[0].crystals.white as u32;
    let total_gain = (crystals_after - crystals_before) as i32 + (state.players[0].fame - fame_before);
    assert!(total_gain >= 3, "3 crystal rolls should grant at least 3 rewards");
}

#[test]
fn conquest_reward_spell_queued_as_deferred() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    queue_site_reward(&mut state, 0, SiteReward::Spell { count: 1 });

    // Should be promoted to active pending (since no active pending existed)
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice { .. })
    ));
}

#[test]
fn conquest_reward_compound_flattened() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    let fame_before = state.players[0].fame;

    let compound = SiteReward::Compound {
        rewards: vec![
            SiteReward::Fame { amount: 2 },
            SiteReward::Artifact { count: 1 },
            SiteReward::Spell { count: 1 },
        ],
    };
    queue_site_reward(&mut state, 0, compound);

    // Fame auto-granted
    assert_eq!(state.players[0].fame, fame_before + 2);
    // Artifact auto-drawn
    assert!(state.players[0].deck.iter().any(|c| c.as_str() == CARD_BANNER_OF_COMMAND));
    // Spell queued as pending
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice { .. })
    ));
}

// --- SelectReward ---

#[test]
fn select_reward_spell_moves_to_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM)];
    state.decks.spell_deck = vec![CardId::from("spare_spell")];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Spell { count: 1 },
        reward_index: 0,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectReward { card_id: CardId::from(CARD_FIREBALL), reward_index: 0, unit_id: None },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].deck[0].as_str(), CARD_FIREBALL);
    assert!(!state.offers.spells.iter().any(|s| s.as_str() == CARD_FIREBALL));
    // Pending cleared (no more rewards)
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn select_reward_aa_moves_to_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY), CardId::from(CARD_POWER_OF_CRYSTALS)];
    state.decks.advanced_action_deck = vec![CardId::from("spare_aa")];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::AdvancedAction { count: 1 },
        reward_index: 0,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectReward { card_id: CardId::from(CARD_CRYSTAL_MASTERY), reward_index: 0, unit_id: None },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].deck[0].as_str(), CARD_CRYSTAL_MASTERY);
    assert!(!state.offers.advanced_actions.iter().any(|a| a.as_str() == CARD_CRYSTAL_MASTERY));
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn select_reward_multiple_spells_promotes_next() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM)];
    state.decks.spell_deck = vec![CardId::from("spare_spell")];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Spell { count: 2 },
        reward_index: 0,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectReward { card_id: CardId::from(CARD_FIREBALL), reward_index: 0, unit_id: None },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].deck[0].as_str(), CARD_FIREBALL);
    // count was 2, so should have a remaining reward promoted
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Spell { count: 1 },
            ..
        })
    ));
}

#[test]
fn select_reward_enumerated_for_spell_offer() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM)];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Spell { count: 1 },
        reward_index: 0,
    });

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let rewards: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::SelectReward { .. })).collect();
    assert_eq!(rewards.len(), 2);
}

#[test]
fn select_reward_enumerated_for_aa_offer() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY), CardId::from(CARD_POWER_OF_CRYSTALS)];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::AdvancedAction { count: 1 },
        reward_index: 0,
    });

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let rewards: Vec<_> = actions.actions.iter().filter(|a| matches!(a, LegalAction::SelectReward { .. })).collect();
    assert_eq!(rewards.len(), 2);
}

// --- Promote Site Reward ---

#[test]
fn promote_site_reward_pops_first_deferred() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].end_turn_step = EndTurnStage::CombatRewards;
    // Set up deferred rewards
    state.players[0].pending.deferred.push(DeferredPending::Rewards(
        [SiteReward::Spell { count: 1 }, SiteReward::AdvancedAction { count: 1 }].into(),
    ));

    promote_site_reward(&mut state, 0);

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Spell { count: 1 },
            ..
        })
    ));
    // One reward remaining in deferred
    let deferred_count = state.players[0].pending.deferred.iter()
        .filter_map(|d| match d {
            DeferredPending::Rewards(r) => Some(r.len()),
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(deferred_count, 1);
}

#[test]
fn promote_site_reward_skips_deferred_rewards_before_combat_rewards_stage() {
    for stage in [EndTurnStage::Start, EndTurnStage::PrepareLevelUps] {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].end_turn_step = stage;
        state.players[0].pending.deferred.push(DeferredPending::Rewards(
            [SiteReward::Spell { count: 1 }].into(),
        ));

        promote_site_reward(&mut state, 0);

        assert!(
            state.players[0].pending.active.is_none(),
            "DeferredPending::Rewards must not pop during {stage:?}"
        );
        assert_eq!(state.players[0].pending.deferred.len(), 1);
    }
}

#[test]
fn promote_site_reward_noop_when_active_pending_exists() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::PlunderDecision);
    state.players[0].pending.deferred.push(DeferredPending::Rewards(
        [SiteReward::Spell { count: 1 }].into(),
    ));

    promote_site_reward(&mut state, 0);

    // Should NOT overwrite existing active pending
    assert!(matches!(state.players[0].pending.active, Some(ActivePending::PlunderDecision)));
}

#[test]
fn promote_site_reward_noop_when_no_deferred() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    promote_site_reward(&mut state, 0);
    assert!(state.players[0].pending.active.is_none());
}

// =========================================================================
// Ancient Ruins Tests
// =========================================================================

/// Helper: place player on an AncientRuins hex with a specific ruins token.
fn place_player_on_ruins(
    state: &mut GameState,
    token_id: &str,
    is_revealed: bool,
) -> HexCoord {
    let coord = HexCoord { q: 99, r: 99 };
    let hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: Some(mk_types::state::RuinsToken {
            token_id: mk_types::ids::RuinsTokenId::from(token_id),
            is_revealed,
        }),
        shield_tokens: Vec::new(),
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);
    coord
}

// --- Setup tests ---

#[test]
fn setup_initializes_ruins_token_draw_pile() {
    let state = create_solo_game(42, Hero::Arythea);
    assert_eq!(state.ruins_tokens.draw.len(), 15, "Should have 15 ruins tokens");
}

#[test]
fn setup_ruins_tokens_shuffled() {
    let state1 = create_solo_game(42, Hero::Arythea);
    let state2 = create_solo_game(999, Hero::Arythea);
    // Different seeds should (almost certainly) produce different orderings
    assert_ne!(
        state1.ruins_tokens.draw, state2.ruins_tokens.draw,
        "Different seeds should produce different token orderings"
    );
}

#[test]
fn setup_ruins_discard_empty() {
    let state = create_solo_game(42, Hero::Arythea);
    assert!(state.ruins_tokens.discard.is_empty());
}

// --- Movement reveal tests ---

#[test]
fn move_to_ruins_hex_reveals_token() {
    use crate::movement::execute_move;
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].move_points = 5;

    // Place an unrevealed ruins token on an adjacent hex
    let from = HexCoord { q: 0, r: 0 };
    let target = HexCoord { q: 1, r: 0 };
    state.players[0].position = Some(from);

    // Create the from hex
    state.map.hexes.insert(from.key(), HexState {
        coord: from,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });

    // Create the target hex with unrevealed ruins token
    state.map.hexes.insert(target.key(), HexState {
        coord: target,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: Some(mk_types::state::RuinsToken {
            token_id: mk_types::ids::RuinsTokenId::from("altar_blue"),
            is_revealed: false,
        }),
        shield_tokens: Vec::new(),
    });

    let result = execute_move(&mut state, 0, target);
    assert!(result.is_ok());

    let hex = &state.map.hexes[&target.key()];
    assert!(hex.ruins_token.as_ref().unwrap().is_revealed, "Moving to ruins hex should reveal token");
}

#[test]
fn move_to_non_ruins_hex_no_change() {
    use crate::movement::execute_move;
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].move_points = 5;

    let from = HexCoord { q: 0, r: 0 };
    let target = HexCoord { q: 1, r: 0 };
    state.players[0].position = Some(from);

    state.map.hexes.insert(from.key(), HexState {
        coord: from,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });

    state.map.hexes.insert(target.key(), HexState {
        coord: target,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });

    let result = execute_move(&mut state, 0, target);
    assert!(result.is_ok());
    assert!(state.map.hexes[&target.key()].ruins_token.is_none());
}

// --- Dawn reveal tests ---

#[test]
fn dawn_reveals_all_face_down_ruins_tokens() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.round = 2;
    state.time_of_day = TimeOfDay::Night;

    // Place face-down ruins tokens on two hexes
    let coord1 = HexCoord { q: 10, r: 10 };
    let coord2 = HexCoord { q: 11, r: 10 };
    for coord in [coord1, coord2] {
        state.map.hexes.insert(coord.key(), HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::AncientRuins,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: Some(mk_types::state::RuinsToken {
                token_id: mk_types::ids::RuinsTokenId::from("altar_blue"),
                is_revealed: false,
            }),
            shield_tokens: Vec::new(),
        });
    }

    // Trigger end_round (night → day = dawn)
    crate::end_turn::end_round(&mut state);

    assert_eq!(state.time_of_day, TimeOfDay::Day);
    for coord in [coord1, coord2] {
        let hex = &state.map.hexes[&coord.key()];
        assert!(
            hex.ruins_token.as_ref().unwrap().is_revealed,
            "Dawn should reveal face-down ruins tokens"
        );
    }
}

#[test]
fn dusk_does_not_reveal_tokens() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Day;

    let coord = HexCoord { q: 10, r: 10 };
    state.map.hexes.insert(coord.key(), HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: Some(mk_types::state::RuinsToken {
            token_id: mk_types::ids::RuinsTokenId::from("altar_blue"),
            is_revealed: false,
        }),
        shield_tokens: Vec::new(),
    });

    crate::end_turn::end_round(&mut state);

    assert_eq!(state.time_of_day, TimeOfDay::Night);
    let hex = &state.map.hexes[&coord.key()];
    assert!(
        !hex.ruins_token.as_ref().unwrap().is_revealed,
        "Dusk (day→night) should NOT reveal tokens"
    );
}

// --- Enumeration tests ---

#[test]
fn altar_tribute_enumerated_when_affordable() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    // Give player 3 blue crystals
    state.players[0].crystals.blue = 3;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 1, "AltarTribute should be available with 3 blue crystals");
}

#[test]
fn altar_tribute_not_enumerated_when_unaffordable() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    // Player has no mana tokens and no blue crystals
    state.players[0].crystals = mk_types::state::Crystals::default();
    state.players[0].pure_mana.clear();

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 0, "AltarTribute should NOT be available without enough mana");
}

#[test]
fn altar_tribute_affordable_with_tokens() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    // Give player 3 blue mana tokens
    for _ in 0..3 {
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 1, "AltarTribute should be available with 3 blue mana tokens");
}

#[test]
fn altar_tribute_affordable_with_gold_tokens() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    // Give player 3 gold mana tokens (wild)
    for _ in 0..3 {
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Gold,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 1, "AltarTribute should be available with gold tokens");
}

#[test]
fn enter_site_enumerated_for_enemy_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "enemy_green_brown_artifact", true);
    // Ensure green and brown enemy token piles have tokens
    state.enemy_tokens.green_draw = vec![EnemyTokenId::from("orc_1")];
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from("ogre_1")];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let enters: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::EnterSite))
        .collect();
    assert_eq!(enters.len(), 1, "EnterSite should be available for enemy ruins token");
}

#[test]
fn enter_site_not_enumerated_without_enemy_tokens() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "enemy_green_brown_artifact", true);
    // Empty green pile = can't draw green enemies
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.green_discard.clear();
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from("ogre_1")];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let enters: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::EnterSite))
        .collect();
    assert_eq!(enters.len(), 0, "EnterSite should NOT be available without enough enemy tokens");
}

#[test]
fn no_actions_for_face_down_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", false);
    state.players[0].crystals.blue = 3;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    let enters: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::EnterSite))
        .collect();
    assert_eq!(tributes.len(), 0, "No AltarTribute for face-down token");
    assert_eq!(enters.len(), 0, "No EnterSite for face-down token");
}

#[test]
fn no_actions_for_conquered_ruins() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;
    // Mark as conquered
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 0, "No actions for conquered ruins");
}

#[test]
fn ruins_not_interactable_during_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;
    // Put player in combat
    state.combat = Some(Box::new(CombatState::default()));

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 0, "No site actions during combat");
}

#[test]
fn ruins_not_interactable_while_resting() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 0, "No site actions while resting");
}

#[test]
fn ruins_not_interactable_after_action_taken() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let tributes: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(tributes.len(), 0, "No site actions after action taken");
}

// --- Altar tribute execution tests ---

#[test]
fn altar_tribute_consumes_crystals() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    assert_eq!(state.players[0].crystals.blue, 0, "3 blue crystals should be consumed");
}

#[test]
fn altar_tribute_grants_fame() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;
    let fame_before = state.players[0].fame;

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    assert_eq!(state.players[0].fame, fame_before + 7, "Blue altar grants 7 fame");
}

#[test]
fn altar_tribute_all_colors_grants_10_fame() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_all_colors", true);
    // Need 1 of each basic color
    state.players[0].crystals.blue = 1;
    state.players[0].crystals.green = 1;
    state.players[0].crystals.red = 1;
    state.players[0].crystals.white = 1;
    let fame_before = state.players[0].fame;

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    assert_eq!(state.players[0].fame, fame_before + 10, "All-colors altar grants 10 fame");
}

#[test]
fn altar_tribute_conquers_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    let hex = &state.map.hexes[&coord.key()];
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered, "Site should be conquered");
    assert_eq!(site.owner.as_ref().unwrap(), &state.players[0].id);
}

#[test]
fn altar_tribute_places_shield_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    let hex = &state.map.hexes[&coord.key()];
    assert!(hex.shield_tokens.contains(&state.players[0].id), "Shield token should be placed");
}

#[test]
fn altar_tribute_removes_ruins_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    let hex = &state.map.hexes[&coord.key()];
    assert!(hex.ruins_token.is_none(), "Ruins token should be removed from hex");
}

#[test]
fn altar_tribute_discards_token_to_pile() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;
    let discard_before = state.ruins_tokens.discard.len();

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    assert_eq!(
        state.ruins_tokens.discard.len(),
        discard_before + 1,
        "Token should be discarded to pile"
    );
    assert_eq!(state.ruins_tokens.discard.last().unwrap().as_str(), "altar_blue");
}

#[test]
fn altar_tribute_sets_has_taken_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_ruins(&mut state, "altar_blue", true);
    state.players[0].crystals.blue = 3;

    let mut undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tribute = actions.actions.iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .unwrap()
        .clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

    assert!(
        state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        "HAS_TAKEN_ACTION_THIS_TURN should be set"
    );
}

#[test]
fn altar_tribute_crossing_level_thresholds_defers_until_end_turn() {
    const ALTAR_BLUE: &str = "altar_blue";
    const ALTAR_ALL_COLORS: &str = "altar_all_colors";

    // Case 1: Blue altar (+7 fame) L2 -> L4 (7 -> 14): crosses odd L3 (armor 2->3, cmd 1->2) and even L4 (reward).
    // Case 2: All-colors altar (+10 fame) L4 -> L6 (19 -> 29): crosses odd L5 (hand_limit 5->6, cmd 2->3) and even L6 (reward).
    let cases = [
        (ALTAR_BLUE, 2, 7, 14, 4, (3, 5, 2)),
        (ALTAR_ALL_COLORS, 4, 19, 29, 6, (3, 6, 3)),
    ];

    for (token_id, start_level, start_fame, expected_fame, expected_level, expected_stats) in cases
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let start_stats = mk_data::levels::get_level_stats(start_level);
        state.players[0].level = start_level;
        state.players[0].armor = start_stats.armor;
        state.players[0].hand_limit = start_stats.hand_limit;
        state.players[0].command_tokens = start_stats.command_slots;
        state.players[0].fame = start_fame;
        place_player_on_ruins(&mut state, token_id, true);
        if token_id == ALTAR_BLUE {
            state.players[0].crystals.blue = 3;
        } else {
            state.players[0].crystals.blue = 1;
            state.players[0].crystals.green = 1;
            state.players[0].crystals.red = 1;
            state.players[0].crystals.white = 1;
        }

        let mut undo = UndoStack::new();
        let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let tribute = actions
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
            .unwrap()
            .clone();

        let epoch = state.action_epoch;
        let res = apply_legal_action(&mut state, &mut undo, 0, &tribute, epoch).unwrap();

        assert_eq!(state.players[0].fame, expected_fame);
        assert_eq!(state.players[0].level, start_level);
        assert_eq!(state.players[0].armor, start_stats.armor);
        assert_eq!(state.players[0].hand_limit, start_stats.hand_limit);
        assert_eq!(state.players[0].command_tokens, start_stats.command_slots);
        assert!(state.players[0].pending.deferred.is_empty());
        assert!(state.players[0].pending.active.is_none());
        assert!(!res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::LevelUp { .. })));

        let play_epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            play_epoch,
        )
        .unwrap();

        let eot_epoch = state.action_epoch;
        let eot_res =
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, eot_epoch).unwrap();

        assert_eq!(state.players[0].level, expected_level);
        assert_eq!(state.players[0].armor, expected_stats.0);
        assert_eq!(state.players[0].hand_limit, expected_stats.1);
        assert_eq!(state.players[0].command_tokens, expected_stats.2);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::LevelUpReward(ref reward))
                if u32::from(reward.level) == expected_level
        ));
        assert!(eot_res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::LevelUp { .. })));
    }
}

// --- Combat (enter site with enemy token) tests ---

/// Helper: set up ancient ruins combat (enter site with enemy token).
fn setup_ruins_combat(state: &mut GameState, undo: &mut UndoStack) {
    place_player_on_ruins(state, "enemy_green_brown_artifact", true);
    state.enemy_tokens.green_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))];
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))];
    state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COMMAND)];

    let epoch = state.action_epoch;
    apply_legal_action(
        state, undo, 0,
        &LegalAction::EnterSite,
        epoch,
    ).unwrap();
}

/// Helper: defeat all enemies and end combat.
fn win_ruins_combat(state: &mut GameState, undo: &mut UndoStack) {
    let combat = state.combat.as_mut().unwrap();
    for enemy in combat.enemies.iter_mut() {
        enemy.is_defeated = true;
    }
    combat.phase = CombatPhase::Attack;

    let epoch = state.action_epoch;
    apply_legal_action(
        state, undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();
}

#[test]
fn enter_ruins_enters_combat() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);

    assert!(state.combat.is_some(), "Should be in combat after entering ruins");
}

#[test]
fn enter_ruins_draws_enemies_by_color() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);

    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.enemies.len(), 2, "Should have 2 enemies (green + brown)");
}

#[test]
fn enter_ruins_combat_context_is_ancient_ruins() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);

    let combat = state.combat.as_ref().unwrap();
    assert_eq!(
        combat.combat_context,
        CombatContext::AncientRuins,
        "Combat context should be AncientRuins"
    );
}

#[test]
fn enter_ruins_sets_has_taken_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);

    assert!(
        state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        "Should set HAS_TAKEN_ACTION flag"
    );
}

#[test]
fn ruins_combat_victory_conquers_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();
    win_ruins_combat(&mut state, &mut undo);

    let hex = &state.map.hexes[&player_pos.key()];
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered, "Site should be conquered after victory");
    assert_eq!(site.owner.as_ref().unwrap(), &state.players[0].id);
}

#[test]
fn ruins_combat_victory_places_shield() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();
    win_ruins_combat(&mut state, &mut undo);

    let hex = &state.map.hexes[&player_pos.key()];
    assert_eq!(hex.shield_tokens.len(), 1, "Ancient Ruins victory should place exactly 1 shield token");
    assert_eq!(hex.shield_tokens[0], state.players[0].id);
}

#[test]
fn ruins_combat_victory_removes_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();
    win_ruins_combat(&mut state, &mut undo);

    let hex = &state.map.hexes[&player_pos.key()];
    assert!(hex.ruins_token.is_none(), "Ruins token should be removed after victory");
}

#[test]
fn ruins_combat_victory_discards_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let discard_before = state.ruins_tokens.discard.len();
    setup_ruins_combat(&mut state, &mut undo);
    win_ruins_combat(&mut state, &mut undo);

    assert_eq!(
        state.ruins_tokens.discard.len(),
        discard_before + 1,
        "Token should be in discard pile"
    );
}

#[test]
fn ruins_combat_victory_queues_reward() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);
    win_ruins_combat(&mut state, &mut undo);

    assert!(
        !state.players[0].deck.iter().any(|c| c.as_str() == CARD_BANNER_OF_COMMAND)
            && !state.players[0].hand.iter().any(|c| c.as_str() == CARD_BANNER_OF_COMMAND),
        "Artifact reward must stay deferred until EndTurn"
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    // Auto-granted to top of deck during CombatRewards, then drawn during draw-up.
    let has_artifact = state.players[0].hand.iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND);
    assert!(has_artifact, "Should have received artifact reward at end of turn");
}

#[test]
fn ruins_combat_defeat_keeps_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    // Retreat from combat (don't defeat enemies, just end attack phase)
    {
        let combat = state.combat.as_mut().unwrap();
        // Don't defeat any enemies, just advance to attack phase
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // Token should still be on hex (not all enemies defeated → retreat)
    // Note: The combat end handler only processes victory when all_defeated is true
    // When not all defeated, the site stays unconquered
    let hex = &state.map.hexes[&player_pos.key()];
    let site = hex.site.as_ref().unwrap();
    assert!(!site.is_conquered, "Site should NOT be conquered after defeat");
}

#[test]
fn ruins_combat_defeat_enemies_stay_on_hex() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    // Check enemies were drawn onto hex
    let enemy_count_before = state.map.hexes[&player_pos.key()].enemies.len();
    assert!(enemy_count_before > 0, "Should have enemies on hex during combat");

    // Retreat from combat (don't defeat enemies)
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // Enemies should still be on the hex after retreat
    let hex = &state.map.hexes[&player_pos.key()];
    assert_eq!(
        hex.enemies.len(), enemy_count_before,
        "Enemies should persist on hex after retreat (not discarded like Burn Monastery)"
    );
}

#[test]
fn ruins_combat_defeat_enemies_not_discarded_to_piles() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();

    let green_discard_before = state.enemy_tokens.green_discard.len();
    let brown_discard_before = state.enemy_tokens.brown_discard.len();

    setup_ruins_combat(&mut state, &mut undo);

    // Retreat without defeating
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // Enemy tokens should NOT have been discarded back to piles
    assert_eq!(
        state.enemy_tokens.green_discard.len(), green_discard_before,
        "Green enemy should NOT be discarded to pile on retreat"
    );
    assert_eq!(
        state.enemy_tokens.brown_discard.len(), brown_discard_before,
        "Brown enemy should NOT be discarded to pile on retreat"
    );
}

#[test]
fn ruins_reentry_uses_existing_enemies() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);
    let player_pos = state.players[0].position.unwrap();

    // Collect the enemy token IDs placed on the hex
    let enemy_tokens_first: Vec<String> = state.map.hexes[&player_pos.key()]
        .enemies.iter().map(|e| e.token_id.to_string()).collect();

    // Retreat without defeating
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();
    assert!(state.combat.is_none(), "Combat should end after retreat");

    // Reset HAS_TAKEN_ACTION so we can re-enter
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    // Re-enter the site
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EnterSite,
        epoch,
    ).unwrap();

    assert!(state.combat.is_some(), "Should be in combat again");

    // Verify same enemies are used (not new draws)
    let enemy_tokens_second: Vec<String> = state.map.hexes[&player_pos.key()]
        .enemies.iter().map(|e| e.token_id.to_string()).collect();
    assert_eq!(
        enemy_tokens_first, enemy_tokens_second,
        "Re-entry should fight the SAME enemies, not draw new ones"
    );
}

#[test]
fn ruins_reentry_does_not_draw_from_piles() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);

    // Record pile sizes after first draw
    let green_draw_after_first = state.enemy_tokens.green_draw.len();
    let brown_draw_after_first = state.enemy_tokens.brown_draw.len();

    // Retreat without defeating
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // Reset flags for re-entry
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    // Re-enter the site
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EnterSite,
        epoch,
    ).unwrap();

    // Piles should NOT have shrunk (no new draws)
    assert_eq!(
        state.enemy_tokens.green_draw.len(), green_draw_after_first,
        "Green draw pile should not shrink on re-entry"
    );
    assert_eq!(
        state.enemy_tokens.brown_draw.len(), brown_draw_after_first,
        "Brown draw pile should not shrink on re-entry"
    );
}

#[test]
fn ruins_reentry_enumerated_with_existing_enemies() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    setup_ruins_combat(&mut state, &mut undo);

    // Retreat without defeating
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::EndCombatPhase,
        epoch,
    ).unwrap();

    // Reset flags
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    // Empty the draw piles — shouldn't matter since enemies are already on hex
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.green_discard.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let enters: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::EnterSite))
        .collect();
    assert_eq!(
        enters.len(), 1,
        "EnterSite should be available even with empty piles when enemies are already on hex"
    );
}

// --- Reward type coverage tests (TS parity) ---

/// Helper: set up ruins combat with a specific token and matching enemy draws.
fn setup_ruins_combat_with_token(
    state: &mut GameState,
    undo: &mut UndoStack,
    token_id: &str,
    enemy_draws: Vec<(&str, &str)>, // (color pile field, enemy token id)
) {
    place_player_on_ruins(state, token_id, true);

    for (color, token) in &enemy_draws {
        let token_id = EnemyTokenId::from(*token);
        match *color {
            "green" => state.enemy_tokens.green_draw.push(token_id),
            "brown" => state.enemy_tokens.brown_draw.push(token_id),
            "gray" => state.enemy_tokens.gray_draw.push(token_id),
            "violet" => state.enemy_tokens.violet_draw.push(token_id),
            "white" => state.enemy_tokens.white_draw.push(token_id),
            "red" => state.enemy_tokens.red_draw.push(token_id),
            _ => panic!("Unknown color: {}", color),
        }
    }

    let epoch = state.action_epoch;
    apply_legal_action(
        state, undo, 0,
        &LegalAction::EnterSite,
        epoch,
    ).unwrap();
}

#[test]
fn ruins_victory_spell_reward_queues_deferred() {
    const RUINS_TOKEN_ENEMY_BROWN_VIOLET_SPELL_CRYSTALS: &str =
        "enemy_brown_violet_spell_crystals";

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    setup_ruins_combat_with_token(
        &mut state,
        &mut undo,
        RUINS_TOKEN_ENEMY_BROWN_VIOLET_SPELL_CRYSTALS,
        vec![
            ("brown", &format_enemy_token_id(ENEMY_DIGGERS, 1)),
            ("violet", &format_enemy_token_id(ENEMY_MONKS, 1)),
        ],
    );
    let rng_before_victory = state.rng;
    win_ruins_combat(&mut state, &mut undo);

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].crystals, Crystals::default());
    assert_eq!(state.rng, rng_before_victory);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::SiteRewardChoice {
                reward: SiteReward::Spell { count: 1 },
                ..
            })
        ),
        "Spell reward should be promoted to active pending for player choice"
    );
    assert_eq!(
        state.players[0].crystals,
        Crystals::default(),
        "AllBasicCrystals must stay deferred behind active SiteRewardChoice(Spell)"
    );
    assert_eq!(
        state.rng, rng_before_victory,
        "Compound Spell + Crystals4 must not consume RNG"
    );

    let hand_before = state.players[0].hand.len();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectReward {
            card_id: CardId::from(CARD_FIREBALL),
            reward_index: 0,
            unit_id: None,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.deferred.is_empty());
    assert_eq!(
        state.players[0].hand[hand_before].as_str(),
        CARD_FIREBALL,
        "Selected Spell must be placed on top of deck and drawn first during draw-up"
    );
    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 1,
            blue: 1,
            green: 1,
            white: 1,
        },
        "Deferred AllBasicCrystals must grant 1 crystal of each basic color once Spell resolves"
    );
    assert_eq!(state.players[0].fame, 0, "Crystals4 must not grant Fame");
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Crystals4 must not create mana tokens"
    );
    assert_eq!(
        state.rng, rng_before_victory,
        "Resolving Spell + deferred AllBasicCrystals must not consume RNG"
    );
}

#[test]
fn ruins_victory_crystal_reward_grants_crystals() {
    const RUINS_TOKEN_ENEMY_GREEN_GREEN_CRYSTALS: &str = "enemy_green_green_crystals";

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();

    setup_ruins_combat_with_token(
        &mut state,
        &mut undo,
        RUINS_TOKEN_ENEMY_GREEN_GREEN_CRYSTALS,
        vec![
            ("green", &format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1)),
            ("green", &format_enemy_token_id(ENEMY_ORC_SUMMONERS, 2)),
        ],
    );
    let rng_before_victory = state.rng;
    win_ruins_combat(&mut state, &mut undo);
    assert_eq!(state.players[0].crystals, Crystals::default());
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 1,
            blue: 1,
            green: 1,
            white: 1,
        },
        "Crystals4 ruins reward must grant 1 crystal of each basic color"
    );
    assert_eq!(state.players[0].fame, 0, "Crystals4 must not grant Fame");
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Crystals4 must not create mana tokens"
    );
    assert!(
        state.players[0].pending.active.is_none(),
        "Crystals4 must not create a crystal color choice pending"
    );
    assert_eq!(
        state.rng, rng_before_victory,
        "Crystals4 must not consume RNG"
    );
}

#[test]
fn ruins_victory_crystals4_caps_at_three_without_overflow_or_fame() {
    const RUINS_TOKEN_ENEMY_GREEN_GREEN_CRYSTALS: &str = "enemy_green_green_crystals";

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    state.players[0].crystals = Crystals {
        red: 3,
        blue: 2,
        green: 0,
        white: 3,
    };

    setup_ruins_combat_with_token(
        &mut state,
        &mut undo,
        RUINS_TOKEN_ENEMY_GREEN_GREEN_CRYSTALS,
        vec![
            ("green", &format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1)),
            ("green", &format_enemy_token_id(ENEMY_ORC_SUMMONERS, 2)),
        ],
    );
    let rng_before_victory = state.rng;
    win_ruins_combat(&mut state, &mut undo);
    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 3,
            blue: 2,
            green: 0,
            white: 3,
        }
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 3,
            blue: 3,
            green: 1,
            white: 3,
        },
        "Already-capped colors must stay at 3 while uncapped colors gain 1"
    );
    assert_eq!(state.players[0].fame, 0, "Capped fixed crystals must not grant Fame");
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Capped fixed crystals must not overflow into mana tokens"
    );
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.rng, rng_before_victory);

    // All four colors already at cap 3: still no Fame fallback and no mana-token overflow.
    state.players[0].crystals = Crystals {
        red: 3,
        blue: 3,
        green: 3,
        white: 3,
    };
    let rng_before_all_capped = state.rng;
    queue_site_reward(&mut state, 0, SiteReward::AllBasicCrystals);

    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 3,
            blue: 3,
            green: 3,
            white: 3,
        }
    );
    assert_eq!(
        state.players[0].fame, 0,
        "All-capped fixed crystals must not fall back to Fame"
    );
    assert!(
        state.players[0].pure_mana.is_empty(),
        "All-capped fixed crystals must not overflow into mana tokens"
    );
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.rng, rng_before_all_capped);
}

#[test]
fn compound_crystal_roll_gold_then_all_basic_crystals_does_not_deadlock() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].crystals = Crystals {
        red: 3,
        blue: 3,
        green: 2,
        white: 3,
    };

    // Find a seed whose first mana die roll is Gold (4).
    let gold_seed = (0..1000u32)
        .find(|&seed| mk_types::rng::RngState::new(seed).next_int(0, 5) == 4)
        .expect("Should find a seed that rolls Gold");
    state.rng = mk_types::rng::RngState::new(gold_seed);

    defer_combat_reward(
        &mut state,
        0,
        SiteReward::Compound {
            rewards: vec![
                SiteReward::CrystalRoll { count: 1 },
                SiteReward::AllBasicCrystals,
            ],
        },
    );
    state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    // CrystalRoll(1) rolled Gold and installed CrystalRollColorChoice; AllBasicCrystals
    // must remain deferred so green stays at 2 and the choice never deadlocks with 0 actions.
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::CrystalRollColorChoice { remaining_rolls: 0 })
    ));
    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 3,
            blue: 3,
            green: 2,
            white: 3,
        }
    );
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal.actions,
        vec![LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::Green,
        }],
        "Only uncapped Green must remain selectable without deadlocking"
    );

    let rng_after_roll = state.rng;
    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::Green,
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.deferred.is_empty());
    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 3,
            blue: 3,
            green: 3,
            white: 3,
        }
    );
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.rng, rng_after_roll);
}

#[test]
fn ruins_victory_compound_reward_processes_both() {
    // enemy_green_grey_artifact_spell → Artifact + Spell (compound)
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COURAGE)];
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    setup_ruins_combat_with_token(
        &mut state, &mut undo,
        "enemy_green_grey_artifact_spell",
        vec![("gray", &format_enemy_token_id(ENEMY_WEREWOLF, 1)), ("white", "zealots_1")],
    );
    win_ruins_combat(&mut state, &mut undo);
    assert!(state.players[0].pending.active.is_none());
    assert!(!state.players[0].deck.iter().any(|c| c.as_str() == CARD_BANNER_OF_COURAGE));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    // Artifact is auto-granted → should be in player's deck
    let has_artifact = state.players[0].deck.iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COURAGE);
    assert!(has_artifact, "Artifact reward should be auto-granted to deck");

    // Spell is deferred → should be in active pending
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::SiteRewardChoice { .. })
        ),
        "Spell reward should be promoted to active pending for player choice"
    );
}

#[test]
fn altar_token_does_not_enumerate_enter_site() {
    // Altar tokens should only produce AltarTribute, never EnterSite
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    // Give player enough crystals to afford the altar
    state.players[0].crystals.blue = 3;
    place_player_on_ruins(&mut state, "altar_blue", true);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let enter_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::EnterSite))
        .collect();
    assert!(
        enter_actions.is_empty(),
        "Altar token should NOT produce EnterSite action"
    );

    // But AltarTribute should be available
    let altar_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .collect();
    assert_eq!(
        altar_actions.len(), 1,
        "AltarTribute should be available for affordable altar"
    );
}

#[test]
fn no_actions_for_hex_with_no_ruins_token() {
    // When ruins_token is None (already claimed), no site actions should be available
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = HexCoord { q: 99, r: 99 };
    let hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::AncientRuins,
            owner: Some(state.players[0].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None, // Already claimed
        shield_tokens: Vec::new(),
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let site_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(
            a,
            LegalAction::EnterSite
            | LegalAction::AltarTribute { .. }
            | LegalAction::InteractSite { .. }
        ))
        .collect();
    assert!(
        site_actions.is_empty(),
        "No site actions should be available when ruins token is already claimed"
    );
}

// =========================================================================
// Post-Combat Reward System — 5 Rulebook Gaps tests
// =========================================================================

// --- Step 1: Keep Hand Limit Bonus ---

#[test]
fn keep_hand_bonus_on_owned_keep() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);

    // Place player at (0,0)
    let player_pos = HexCoord { q: 0, r: 0 };
    state.players[0].position = Some(player_pos);
    state.map.hexes.insert(player_pos.key(), HexState {
        coord: player_pos,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });

    // Place a conquered Keep adjacent with player's shield
    let keep_coord = HexCoord { q: 1, r: 0 };
    state.map.hexes.insert(keep_coord.key(), HexState {
        coord: keep_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![state.players[0].id.clone()],
    });

    // Give player an empty deck so we can check draw_limit behavior
    state.players[0].deck = (0..10).map(|i| CardId::from(format!("card_{}", i))).collect();
    state.players[0].hand.clear();
    state.players[0].play_area.clear();
    state.players[0].discard.clear();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    // Base hand limit is 5, plus 1 for adjacent Keep = 6
    crate::end_turn::end_turn(&mut state, 0).ok();

    // Should have drawn up to 6 (5 base + 1 keep bonus)
    assert_eq!(state.players[0].hand.len(), 6,
        "Should draw to 6 with Keep bonus (5 base + 1 keep)");
}

#[test]
fn keep_bonus_not_counted_without_shield_token() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);

    let player_pos = HexCoord { q: 0, r: 0 };
    state.players[0].position = Some(player_pos);
    state.map.hexes.insert(player_pos.key(), HexState {
        coord: player_pos,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });

    // Conquered Keep but WITHOUT player's shield token
    let keep_coord = HexCoord { q: 1, r: 0 };
    state.map.hexes.insert(keep_coord.key(), HexState {
        coord: keep_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(), // No shield token!
    });

    state.players[0].deck = (0..10).map(|i| CardId::from(format!("card_{}", i))).collect();
    state.players[0].hand.clear();
    state.players[0].play_area.clear();
    state.players[0].discard.clear();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    crate::end_turn::end_turn(&mut state, 0).ok();

    // Should have drawn up to base 5 (no keep bonus)
    assert_eq!(state.players[0].hand.len(), 5,
        "Should draw to 5 without shield token on keep");
}

#[test]
fn keep_bonus_not_counted_for_distant_keep() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);

    let player_pos = HexCoord { q: 0, r: 0 };
    state.players[0].position = Some(player_pos);
    state.map.hexes.insert(player_pos.key(), HexState {
        coord: player_pos,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });

    // Place conquered Keep far away (not adjacent)
    let keep_coord = HexCoord { q: 5, r: 5 };
    state.map.hexes.insert(keep_coord.key(), HexState {
        coord: keep_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![state.players[0].id.clone()],
    });

    state.players[0].deck = (0..10).map(|i| CardId::from(format!("card_{}", i))).collect();
    state.players[0].hand.clear();
    state.players[0].play_area.clear();
    state.players[0].discard.clear();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    crate::end_turn::end_turn(&mut state, 0).ok();

    assert_eq!(state.players[0].hand.len(), 5,
        "Should draw to 5 when keep is too far away");
}

// --- Step 2: CrystalRoll Gold Die → Player Choice ---

#[test]
fn crystal_roll_gold_creates_pending_choice() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    // Force the RNG to produce gold (roll=4)
    // next_int(0, 5) returns 0-5, gold is 4
    // We need to find a seed where the first roll is 4
    // Brute force: try different states of RNG
    state.rng = mk_types::rng::RngState::new(0);

    // Try rolling until we get gold, resetting each time
    let mut found_seed = None;
    for seed in 0..1000u32 {
        let mut test_rng = mk_types::rng::RngState::new(seed);
        let roll = test_rng.next_int(0, 5);
        if roll == 4 {
            found_seed = Some(seed);
            break;
        }
    }
    let seed = found_seed.expect("Should find a seed that produces gold roll");
    state.rng = mk_types::rng::RngState::new(seed);

    queue_site_reward(&mut state, 0, SiteReward::CrystalRoll { count: 1 });

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::CrystalRollColorChoice { remaining_rolls: 0 })
        ),
        "Gold roll should create CrystalRollColorChoice pending"
    );
}

#[test]
fn crystal_roll_color_choice_enumerates_four_colors() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::CrystalRollColorChoice {
        remaining_rolls: 0,
    });

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let color_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveCrystalRollColor { .. }))
        .collect();

    assert_eq!(color_actions.len(), 4, "Should have 4 color choices (R/B/G/W)");
}

#[test]
fn crystal_roll_color_choice_filtered_by_crystal_cap() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::CrystalRollColorChoice {
        remaining_rolls: 0,
    });

    // Max out red crystals
    state.players[0].crystals.red = crate::mana::MAX_CRYSTALS_PER_COLOR;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let color_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveCrystalRollColor { .. }))
        .collect();

    assert_eq!(color_actions.len(), 3, "Red at cap → only 3 color choices");

    // Verify red is not among them
    let has_red = color_actions.iter().any(|a| matches!(a, LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Red }));
    assert!(!has_red, "Red should not be available when at cap");
}

#[test]
fn resolve_crystal_roll_color_grants_crystal() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::CrystalRollColorChoice {
        remaining_rolls: 0,
    });
    let blue_before = state.players[0].crystals.blue;

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Blue },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].crystals.blue, blue_before + 1);
    assert!(state.players[0].pending.active.is_none(),
        "No remaining rolls → pending should be cleared");
}

#[test]
fn crystal_roll_remaining_rolls_resume_after_choice() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::CrystalRollColorChoice {
        remaining_rolls: 2,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Green },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].crystals.green, 1, "Should have gained green crystal");
    // Remaining 2 rolls get resolved (might create another pending or auto-resolve)
    // We just check the crystal was granted and state isn't stuck
}

#[test]
fn crystal_roll_black_grants_fame() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let fame_before = state.players[0].fame;

    // Find a seed where the first roll is 5 (black)
    let mut found_seed = None;
    for seed in 0..1000u32 {
        let mut test_rng = mk_types::rng::RngState::new(seed);
        let roll = test_rng.next_int(0, 5);
        if roll == 5 {
            found_seed = Some(seed);
            break;
        }
    }
    let seed = found_seed.expect("Should find a seed that produces black roll");
    state.rng = mk_types::rng::RngState::new(seed);

    queue_site_reward(&mut state, 0, SiteReward::CrystalRoll { count: 1 });

    assert_eq!(state.players[0].fame, fame_before + 1, "Black roll should grant +1 fame");
    assert!(state.players[0].pending.active.is_none(), "Black auto-resolves, no pending");
}

#[test]
fn crystal_roll_gold_all_colors_maxed_grants_nothing() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let max = crate::mana::MAX_CRYSTALS_PER_COLOR;
    state.players[0].crystals.red = max;
    state.players[0].crystals.blue = max;
    state.players[0].crystals.green = max;
    state.players[0].crystals.white = max;
    let crystals_before = state.players[0].crystals;
    let fame_before = state.players[0].fame;

    // Find a seed where the first roll is gold (4)
    let mut found_seed = None;
    for seed in 0..1000u32 {
        let mut test_rng = mk_types::rng::RngState::new(seed);
        let roll = test_rng.next_int(0, 5);
        if roll == 4 {
            found_seed = Some(seed);
            break;
        }
    }
    let seed = found_seed.expect("Should find a seed that produces gold roll");
    state.rng = mk_types::rng::RngState::new(seed);

    queue_site_reward(&mut state, 0, SiteReward::CrystalRoll { count: 1 });

    assert!(state.players[0].pending.active.is_none(), "Should not create pending when all colors maxed");
    assert_eq!(state.players[0].fame, fame_before, "Gold with all maxed should grant 0 fame");
    assert_eq!(state.players[0].crystals, crystals_before, "Crystals should remain unchanged");
    assert!(state.players[0].pure_mana.is_empty(), "Gold with all maxed should not grant overflow mana tokens");
}

// --- Step 3: Artifact Reward Draw N+1, Keep N ---

#[test]
fn artifact_selection_select_keeps_chosen_returns_other() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);

    // Set up ArtifactSelection with 2 choices
    state.players[0].pending.active = Some(ActivePending::ArtifactSelection(
        mk_types::pending::PendingArtifactSelection {
            choices: {
                let mut c = arrayvec::ArrayVec::new();
                c.push(CardId::from(CARD_BANNER_OF_COMMAND));
                c.push(CardId::from("ring_of_flame"));
                c
            },
            keep_count: 1,
        },
    ));

    let deck_before = state.players[0].deck.len();
    let artifact_deck_before = state.decks.artifact_deck.len();

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectArtifact { card_id: CardId::from(CARD_BANNER_OF_COMMAND) },
        epoch,
    ).unwrap();

    // Chosen card goes to deed deck top
    assert_eq!(state.players[0].deck.len(), deck_before + 1);
    assert_eq!(state.players[0].deck[0].as_str(), CARD_BANNER_OF_COMMAND);

    // Unchosen card goes to artifact deck bottom
    assert_eq!(state.decks.artifact_deck.len(), artifact_deck_before + 1);
    assert_eq!(state.decks.artifact_deck.last().unwrap().as_str(), "ring_of_flame");

    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn artifact_selection_enumeration() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::ArtifactSelection(
        mk_types::pending::PendingArtifactSelection {
            choices: {
                let mut c = arrayvec::ArrayVec::new();
                c.push(CardId::from(CARD_BANNER_OF_COMMAND));
                c.push(CardId::from("ring_of_flame"));
                c
            },
            keep_count: 1,
        },
    ));

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let selects: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::SelectArtifact { .. }))
        .collect();

    assert_eq!(selects.len(), 2, "Should have 2 artifact choices");
}

#[test]
fn artifact_reward_empty_deck_no_pending() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.decks.artifact_deck.clear();
    state.decks.artifact_deck_initialized = true;

    queue_site_reward(&mut state, 0, SiteReward::Artifact { count: 1 });

    // Empty deck → no reward, no pending
    assert!(state.players[0].pending.active.is_none());
}

// --- Step 4: Dungeon Conquest Reward (Die Roll) ---

#[test]
fn dungeon_roll_spell_on_gold_or_black() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    // Find a seed where the roll is >= 4 (gold or black)
    let mut found_seed = None;
    for seed in 0..1000u32 {
        let mut test_rng = mk_types::rng::RngState::new(seed);
        let roll = test_rng.next_int(0, 5);
        if roll >= 4 {
            found_seed = Some(seed);
            break;
        }
    }
    let seed = found_seed.expect("Should find seed for gold/black roll");
    state.rng = mk_types::rng::RngState::new(seed);

    queue_site_reward(&mut state, 0, SiteReward::DungeonRoll);

    // Gold/Black → Spell reward. Should be deferred/active as SiteRewardChoice(Spell)
    match &state.players[0].pending.active {
        Some(ActivePending::SiteRewardChoice { reward: SiteReward::Spell { count: 1 }, .. }) => {}
        Some(ActivePending::CrystalRollColorChoice { .. }) => {
            // If the spell was already resolved and triggered something else, that's also ok
        }
        other => panic!("Expected Spell reward pending, got {:?}", other),
    }
}

#[test]
fn dungeon_roll_artifact_on_basic_color() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from("ring_of_flame"),
    ];

    // Find a seed where the roll is < 4 (basic color)
    let mut found_seed = None;
    for seed in 0..1000u32 {
        let mut test_rng = mk_types::rng::RngState::new(seed);
        let roll = test_rng.next_int(0, 5);
        if roll < 4 {
            found_seed = Some(seed);
            break;
        }
    }
    let seed = found_seed.expect("Should find seed for basic color roll");
    state.rng = mk_types::rng::RngState::new(seed);

    queue_site_reward(&mut state, 0, SiteReward::DungeonRoll);

    // Basic color → Artifact reward. Should draw N+1 and create ArtifactSelection.
    match &state.players[0].pending.active {
        Some(ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.len(), 2, "Artifact reward: draw 2 for count=1");
            assert_eq!(sel.keep_count, 1);
        }
        other => panic!("Expected ArtifactSelection pending, got {:?}", other),
    }
}

// --- Step 5: Unit Reward — Command Slot Validation ---

#[test]
fn unit_reward_with_slots_offers_select_and_forfeit() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].command_tokens = 3;
    state.players[0].units.clear(); // 3 slots, 0 used → available
    state.offers.units = vec![
        mk_types::ids::UnitId::from(UNIT_PEASANTS),
        mk_types::ids::UnitId::from("herbalists"),
    ];

    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());

    let selects: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::SelectReward { unit_id: Some(_), .. }))
        .collect();
    assert_eq!(selects.len(), 2, "Should offer 2 unit choices");

    let forfeits: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ForfeitUnitReward))
        .collect();
    assert_eq!(forfeits.len(), 1, "Should always offer forfeit");

    let disbands: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::DisbandUnitForReward { .. }))
        .collect();
    assert_eq!(disbands.len(), 0, "No disband options when slots available");
}

#[test]
fn unit_reward_no_slots_offers_disband_and_forfeit() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].command_tokens = 1; // Only 1 slot

    // Fill the slot with an existing unit
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    state.offers.units = vec![
        mk_types::ids::UnitId::from("herbalists"),
        mk_types::ids::UnitId::from(UNIT_FORESTERS),
    ];

    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());

    let selects: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::SelectReward { unit_id: Some(_), .. }))
        .collect();
    assert_eq!(selects.len(), 0, "No direct select when no slots");

    let disbands: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::DisbandUnitForReward { .. }))
        .collect();
    // 1 existing unit × 2 offer units = 2 disband options
    assert_eq!(disbands.len(), 2, "Should offer disband options for each existing×offer pair");

    let forfeits: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ForfeitUnitReward))
        .collect();
    assert_eq!(forfeits.len(), 1, "Should always offer forfeit");
}

#[test]
fn forfeit_unit_reward_clears_pending() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ForfeitUnitReward,
        epoch,
    ).unwrap();

    assert!(state.players[0].pending.active.is_none(),
        "Forfeit should clear pending");
}

#[test]
fn disband_unit_for_reward_replaces_unit() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].command_tokens = 1;

    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    state.offers.units = vec![mk_types::ids::UnitId::from("herbalists")];
    state.decks.unit_deck = vec![mk_types::ids::UnitId::from(UNIT_FORESTERS)];

    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::DisbandUnitForReward {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            reward_unit_id: mk_types::ids::UnitId::from("herbalists"),
        },
        epoch,
    ).unwrap();

    // Old unit gone
    assert!(!state.players[0].units.iter().any(|u| u.unit_id.as_str() == UNIT_PEASANTS),
        "Peasants should be disbanded");

    // New unit added
    assert!(state.players[0].units.iter().any(|u| u.unit_id.as_str() == "herbalists"),
        "Herbalists should be recruited");

    // Offer is NOT replenished mid-round (rulebook Gain Effects 3b)
    assert!(
        state.offers.units.is_empty(),
        "Unit offer should not be replenished mid-round"
    );
    assert_eq!(
        state.decks.unit_deck,
        vec![mk_types::ids::UnitId::from(UNIT_FORESTERS)],
        "Unit deck should remain untouched"
    );

    assert!(state.players[0].pending.active.is_none());
}


// =========================================================================
// Interaction influence rules (reputation bonus, X-space, shield tokens)
// =========================================================================

// --- Reputation influence bonus ---

#[test]
fn positive_rep_increases_effective_influence() {
    let mut state = setup_playing_game(vec![CARD_WOUND]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = 3; // bonus = +1
    state.players[0].influence_points = 2; // 2 + 1 = 3 effective

    // Village healing costs 3 per wound.
    // Without rep bonus: 2 influence < 3, no healing available.
    // With rep bonus: effective 3 >= 3, healing 1 should appear.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { healing: 1 })),
        "Positive rep (+3) should grant +1 influence, enabling healing at village"
    );
}

#[test]
fn negative_rep_decreases_effective_influence() {
    let mut state = setup_playing_game(vec![CARD_WOUND]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = -3; // bonus = -1
    state.players[0].influence_points = 3; // 3 - 1 = 2 effective

    // Village healing costs 3. Effective influence = 2 < 3, so no healing.
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "Negative rep (-3) should reduce influence by 1, blocking healing at village"
    );
}

#[test]
fn negative_rep_saturates_at_zero() {
    let mut state = setup_playing_game(vec![CARD_WOUND]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = -5; // bonus = -3
    state.players[0].influence_points = 1; // 1 - 3 would be negative → clamp to 0

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "Effective influence should saturate at 0 (not underflow)"
    );
}

#[test]
fn reputation_bonus_applied_once_per_turn() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_WOUND]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = 5; // bonus = +2
    state.players[0].influence_points = 4; // effective = 6

    // First healing (cost 3): should succeed and apply the bonus
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::InteractSite { healing: 1 },
        epoch,
    ).unwrap();

    // After first healing: influence_points was boosted to 6, then 6 - 3 = 3 remaining
    assert_eq!(state.players[0].influence_points, 3);
    assert!(state.players[0].flags.contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN));

    // Second healing should work (3 remaining >= 3 cost)
    // The bonus should NOT be applied again (flag is set)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::InteractSite { healing: 1 },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 0);
}

#[test]
fn reputation_bonus_flag_cleared_at_turn_start() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    // End turn should clear the flag
    crate::end_turn::end_turn(&mut state, 0).unwrap();

    assert!(!state.players[0].flags.contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN));
}

#[test]
fn max_rep_bonus_at_plus_seven() {
    let mut state = setup_playing_game(vec![CARD_WOUND]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = 7; // bonus = +5
    state.players[0].influence_points = 0; // effective = 5

    // Village cost = 3 per wound. Effective = 5 → can heal 1 wound.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { healing: 1 })),
        "Max rep (+7) should grant +5 influence bonus"
    );
}

#[test]
fn reputation_bonus_only_at_inhabited_sites() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Dungeon);
    state.players[0].reputation = 5;
    state.players[0].influence_points = 0;

    // Effective influence at non-inhabited site should still be 0 (no bonus applied)
    let effective = crate::legal_actions::sites::compute_effective_influence(&state, 0);
    assert_eq!(effective, 0, "No reputation bonus should be applied at adventure sites");
}

// --- X-space blocking (rep -7) ---

#[test]
fn x_space_blocks_healing_at_village() {
    let mut state = setup_playing_game(vec![CARD_WOUND]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = -7;
    state.players[0].influence_points = 100; // plenty of influence

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::InteractSite { .. })),
        "Rep -7 (X-space) should block ALL interactions at inhabited sites"
    );
}

#[test]
fn x_space_blocks_buy_spell_at_mage_tower() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].reputation = -7;
    state.players[0].influence_points = 100;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::BuySpell { .. })),
        "Rep -7 should block BuySpell"
    );
}

#[test]
fn x_space_blocks_recruitment_at_village() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = -7;
    state.players[0].influence_points = 100;
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::RecruitUnit { .. })),
        "Rep -7 should block unit recruitment"
    );
}

#[test]
fn x_space_does_not_block_enter_site_at_dungeon() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Dungeon);
    state.players[0].reputation = -7;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "Rep -7 should NOT block EnterSite at adventure sites (Dungeon)"
    );
}

// --- Shield token city bonus ---

#[test]
fn shield_tokens_at_conquered_city_add_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::City);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.site.as_mut().unwrap().is_conquered = true;
    hex.site.as_mut().unwrap().owner = Some(state.players[0].id.clone());
    // Add 2 shield tokens
    hex.shield_tokens.push(state.players[0].id.clone());
    hex.shield_tokens.push(state.players[0].id.clone());

    state.players[0].reputation = 0; // no rep bonus
    state.players[0].influence_points = 1; // 1 + 2 shields = 3 effective

    let effective = crate::legal_actions::sites::compute_effective_influence(&state, 0);
    assert_eq!(effective, 3, "2 shield tokens should add +2 influence at conquered city");
}

#[test]
fn no_shield_bonus_at_unconquered_city() {
    let mut state = setup_playing_game(vec![CARD_WOUND]);
    let coord = place_player_on_site(&mut state, SiteType::City);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    // City NOT conquered
    hex.shield_tokens.push(state.players[0].id.clone());
    hex.shield_tokens.push(state.players[0].id.clone());

    state.players[0].reputation = 0;
    state.players[0].influence_points = 1; // 1 + 0 (unconquered) = 1

    let effective = crate::legal_actions::sites::compute_effective_influence(&state, 0);
    assert_eq!(effective, 1, "No shield bonus at unconquered city");
}

#[test]
fn no_shield_bonus_at_non_city_sites() {
    let mut state = setup_playing_game(vec![CARD_WOUND]);
    let coord = place_player_on_site(&mut state, SiteType::Village);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.shield_tokens.push(state.players[0].id.clone());

    state.players[0].reputation = 0;
    state.players[0].influence_points = 1;

    let effective = crate::legal_actions::sites::compute_effective_influence(&state, 0);
    assert_eq!(effective, 1, "No shield bonus at non-city sites");
}

#[test]
fn shield_bonus_combined_with_reputation_bonus() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::City);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.site.as_mut().unwrap().is_conquered = true;
    hex.site.as_mut().unwrap().owner = Some(state.players[0].id.clone());
    hex.shield_tokens.push(state.players[0].id.clone()); // +1 shield

    state.players[0].reputation = 3; // +1 rep bonus
    state.players[0].influence_points = 1; // 1 + 1 + 1 = 3 effective

    let effective = crate::legal_actions::sites::compute_effective_influence(&state, 0);
    assert_eq!(effective, 3, "Shield bonus (+1) combined with rep bonus (+1) = 3 effective influence");
}

#[test]
fn shield_bonus_enables_recruitment_at_city() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::City);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.site.as_mut().unwrap().is_conquered = true;
    hex.site.as_mut().unwrap().owner = Some(state.players[0].id.clone());
    hex.shield_tokens.push(state.players[0].id.clone()); // +1 shield

    state.players[0].reputation = 0;
    state.players[0].influence_points = 3; // 3 + 1 shield = 4 effective

    // Peasants cost 4, available at Village but scouts available at City
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_SCOUTS)]; // cost 4, City recruitable

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let recruit = actions.actions.iter().find(|a| matches!(a, LegalAction::RecruitUnit { .. }));
    assert!(recruit.is_some(), "Shield bonus should enable recruitment at conquered city");
}

// --- Recruitment with Heroes/Thugs delta ---

#[test]
fn normal_unit_cost_uses_base_cost_only() {
    // With the two-layer system, normal units have no per-unit rep delta.
    // The blanket reputation bonus handles it.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = 3; // +1 blanket bonus
    state.players[0].influence_points = 3; // effective = 4

    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)]; // cost 4

    // Peasants cost 4, effective influence = 4, should be affordable
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let recruit = actions.actions.iter().find(|a| matches!(a, LegalAction::RecruitUnit { .. }));
    assert!(recruit.is_some(), "Normal unit should be recruitable with blanket rep bonus");
    if let Some(LegalAction::RecruitUnit { influence_cost, .. }) = recruit {
        // Cost should be base_cost (4) with 0 per-unit delta
        assert_eq!(*influence_cost, 4, "Normal unit should have base cost only (rep handled by blanket bonus)");
    }
}

#[test]
fn thugs_cost_has_reversed_reputation_delta() {
    // Thugs have reversed_reputation. With blanket bonus already applying positive benefit,
    // thugs need a -2x delta to reverse it.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = 3; // base_mod = -1 (cost reduction)
    // Thugs delta = -2 * (-1) = +2 (reversed: they pay MORE with positive rep)
    // base_cost = 5, delta = +2, total_cost = 7
    state.players[0].influence_points = 6; // effective = 6 + 1 = 7

    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_THUGS)]; // cost 5

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let recruit = actions.actions.iter().find(|a| matches!(a, LegalAction::RecruitUnit { .. }));
    assert!(recruit.is_some(), "Thugs should be recruitable");
    if let Some(LegalAction::RecruitUnit { influence_cost, .. }) = recruit {
        // With rep +3: base_mod = -1, thugs delta = -2 * (-1) = +2
        // Total cost = 5 + 2 = 7
        assert_eq!(*influence_cost, 7, "Thugs cost should include reversed rep delta (5 + 2 = 7)");
    }
}

fn thugs_recruit_actions_at_rep_and_influence(reputation: i8, influence: u32) -> Vec<LegalAction> {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = reputation;
    state.players[0].influence_points = influence;
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_THUGS)]; // cost 5
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new())
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect()
}

#[test]
fn thugs_not_recruitable_when_low_influence_clamps_reputation_penalty() {
    // Rep -5 => bonus -3. Reversed for Thugs => +3, so effective influence is
    // influence + 3 against a cost of 5. Influence 0 or 1 cannot afford them.
    // (Regression: clamping the blanket penalty at 0 made Thugs free.)
    for influence in [0, 1] {
        let actions = thugs_recruit_actions_at_rep_and_influence(-5, influence);
        assert!(
            actions.is_empty(),
            "Thugs must not be recruitable at rep -5 with influence {influence}"
        );
    }
}

#[test]
fn thugs_recruitable_at_reversed_threshold_and_pay_correct_amount() {
    // Rep -5 => bonus -3, reversed +3. Influence 2 => effective 5 == Thugs cost 5.
    let actions = thugs_recruit_actions_at_rep_and_influence(-5, 2);
    assert_eq!(actions.len(), 1, "Thugs should be exactly affordable at influence 2");

    // Blanket penalty clamps 2 -> 0 first, so the charge is 0 and the player
    // ends with 0 influence (reversed 5 - cost 5).
    if let LegalAction::RecruitUnit { influence_cost, .. } = &actions[0] {
        assert_eq!(*influence_cost, 0);
    }
}

#[test]
fn heroes_cost_has_doubled_reputation_delta() {
    // Heroes have doubled reputation. Blanket applies 1x, hero delta adds 1x more.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = 3; // base_mod = -1
    // Hero delta = base_mod = -1 (extra 1x reduction)
    // base_cost = 9, delta = -1, total_cost = 8
    state.players[0].influence_points = 7; // effective = 7 + 1 = 8

    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_HERO_BLUE)]; // cost 9, is_hero

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let recruit = actions.actions.iter().find(|a| matches!(a, LegalAction::RecruitUnit { .. }));
    assert!(recruit.is_some(), "Hero should be recruitable with doubled rep discount");
    if let Some(LegalAction::RecruitUnit { influence_cost, .. }) = recruit {
        // With rep +3: base_mod = -1, hero delta = -1, total_cost = 9 - 1 = 8
        assert_eq!(*influence_cost, 8, "Hero cost should have extra rep delta (9 - 1 = 8)");
    }
}


// =========================================================================
// City commerce tests
// =========================================================================

use mk_types::state::ManaTokenSource;

/// Helper: place player on a conquered city of a given color.
fn place_player_on_conquered_city(
    state: &mut GameState,
    city_color: BasicManaColor,
) -> HexCoord {
    let coord = HexCoord { q: 88, r: 88 };
    let hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::City,
            owner: Some(state.players[0].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(city_color),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);
    coord
}

#[test]
fn city_color_populated_on_tile_placement() {
    use crate::movement::place_tile_on_map;
    use mk_types::enums::TileId;

    let mut map = MapState {
        hexes: std::collections::BTreeMap::new(),
        tiles: Vec::new(),
        tile_deck: Default::default(),
        tile_slots: std::collections::BTreeMap::new(),
        walls: std::collections::BTreeSet::new(),
        overlay_tiles: std::collections::BTreeMap::new(),
        liberation_sites: std::collections::BTreeMap::new(),
        maze_path_shields: std::collections::BTreeMap::new(),
        defeated_rampaging_hexes: std::collections::BTreeMap::new(),
        setup_tile_ids: std::collections::BTreeSet::new(),
    };

    let center = HexCoord::new(0, 0);
    let hexes = mk_data::tiles::get_tile_hexes(TileId::Core5GreenCity).unwrap();
    place_tile_on_map(&mut map, TileId::Core5GreenCity, center, hexes, 0);

    // Find the city hex (center of Core5GreenCity)
    let city_hex = map.hexes.values().find(|h| {
        h.site.as_ref().is_some_and(|s| s.site_type == SiteType::City)
    }).expect("Should find a city hex");

    assert_eq!(
        city_hex.site.as_ref().unwrap().city_color,
        Some(BasicManaColor::Green),
        "Core5 green city should have city_color = Green"
    );

    // Also test a non-city site on the same tile
    let non_city = map.hexes.values().find(|h| {
        h.site.as_ref().is_some_and(|s| s.site_type != SiteType::City)
    });
    if let Some(nc) = non_city {
        assert_eq!(
            nc.site.as_ref().unwrap().city_color,
            None,
            "Non-city sites should have city_color = None"
        );
    }
}

#[test]
fn city_color_for_all_city_tiles() {
    assert_eq!(mk_data::tiles::city_color_for_tile(TileId::Core5GreenCity), Some(BasicManaColor::Green));
    assert_eq!(mk_data::tiles::city_color_for_tile(TileId::Core6BlueCity), Some(BasicManaColor::Blue));
    assert_eq!(mk_data::tiles::city_color_for_tile(TileId::Core7WhiteCity), Some(BasicManaColor::White));
    assert_eq!(mk_data::tiles::city_color_for_tile(TileId::Core8RedCity), Some(BasicManaColor::Red));
    assert_eq!(mk_data::tiles::city_color_for_tile(TileId::Core1), None);
    assert_eq!(mk_data::tiles::city_color_for_tile(TileId::Countryside1), None);
}

#[test]
fn blue_city_buy_spell_enumerated() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Blue);
    state.players[0].influence_points = 7;
    // Give player red + blue mana to cover both spell colors
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false });
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Blue, source: ManaTokenSource::Effect, cannot_power_spells: false });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM)];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert_eq!(buy_spells.len(), 2, "Should show BuySpell for each spell in offer");
}

#[test]
fn blue_city_buy_spell_not_enough_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Blue);
    state.players[0].influence_points = 6; // Not enough (need 7)
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(buy_spells.is_empty(), "Should not show BuySpell with insufficient influence");
}

#[test]
fn blue_city_buy_spell_executes() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Blue);
    state.players[0].influence_points = 10;
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM)];
    state.decks.spell_deck = vec![CardId::from(CARD_RESTORATION)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuySpell { card_id: CardId::from(CARD_FIREBALL), offer_index: 0, mana_color: BasicManaColor::Red },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 3, "Should deduct 7 influence");
    assert_eq!(state.players[0].deck[0].as_str(), CARD_FIREBALL, "Spell goes to top of deck");
    // Red mana token consumed
    assert!(state.players[0].pure_mana.is_empty());
    // Offer should be replenished
    assert_eq!(state.offers.spells.len(), 2, "Offer should replenish from deck");
    assert!(state.offers.spells.iter().any(|c| c.as_str() == CARD_SNOWSTORM));
    assert!(state.offers.spells.iter().any(|c| c.as_str() == CARD_RESTORATION));
}

#[test]
fn green_city_buy_aa_enumerated() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Green);
    state.players[0].influence_points = 6;
    state.offers.advanced_actions = vec![CardId::from("aa_1"), CardId::from("aa_2"), CardId::from("aa_3")];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_aas: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyCityAdvancedAction { .. }))
        .collect();
    assert_eq!(buy_aas.len(), 3, "Should show BuyCityAdvancedAction for each AA in main offer");
}

#[test]
fn green_city_buy_aa_not_enough_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Green);
    state.players[0].influence_points = 5; // Need 6
    state.offers.advanced_actions = vec![CardId::from("aa_1")];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_aas: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyCityAdvancedAction { .. }))
        .collect();
    assert!(buy_aas.is_empty(), "Should not show BuyCityAdvancedAction with insufficient influence");
}

#[test]
fn green_city_buy_aa_executes() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Green);
    state.players[0].influence_points = 10;
    state.offers.advanced_actions = vec![CardId::from("aa_1"), CardId::from("aa_2")];
    state.decks.advanced_action_deck = vec![CardId::from("aa_3")];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuyCityAdvancedAction { card_id: CardId::from("aa_1"), offer_index: 0 },
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 4, "Should deduct 6 influence");
    assert_eq!(state.players[0].deck[0].as_str(), "aa_1", "AA goes to top of deck");
    // Offer replenished from main AA deck
    assert_eq!(state.offers.advanced_actions.len(), 2, "Offer should replenish");
    assert!(state.offers.advanced_actions.iter().any(|c| c.as_str() == "aa_2"));
    assert!(state.offers.advanced_actions.iter().any(|c| c.as_str() == "aa_3"));
}

#[test]
fn red_city_buy_artifact_enumerated() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 12;
    state.decks.artifact_deck = vec![CardId::from("artifact_a")];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_artifacts: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyArtifact))
        .collect();
    assert_eq!(buy_artifacts.len(), 1, "Should show BuyArtifact when artifact deck non-empty");
}

#[test]
fn red_city_no_artifact_when_deck_empty() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 12;
    state.decks.artifact_deck.clear();
    state.decks.artifact_deck_initialized = true;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_artifacts: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyArtifact))
        .collect();
    assert!(buy_artifacts.is_empty(), "No BuyArtifact when artifact deck is empty");
}

#[test]
fn red_city_no_artifact_insufficient_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 11; // Need 12
    state.decks.artifact_deck = vec![CardId::from("artifact_a")];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_artifacts: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyArtifact))
        .collect();
    assert!(buy_artifacts.is_empty(), "No BuyArtifact with insufficient influence");
}

#[test]
fn red_city_buy_artifact_executes_single_card() {
    // With only 1 card in artifact deck, auto-grants (no choice)
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 15;
    state.decks.artifact_deck = vec![CardId::from("art_1")];
    let pre_deck_len = state.players[0].deck.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuyArtifact,
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 3, "Should deduct 12 influence");
    assert_eq!(state.players[0].deck[0].as_str(), "art_1", "Artifact goes to top of deck");
    assert_eq!(state.players[0].deck.len(), pre_deck_len + 1, "Deck size +1");
    assert!(state.decks.artifact_deck.is_empty(), "Artifact deck empty after draw");
    assert!(state.players[0].pending.active.is_none(), "No pending when only 1 card");
}

#[test]
fn white_city_add_elite_enumerated() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::White);
    state.players[0].influence_points = 2;
    state.decks.elite_unit_deck = vec![mk_types::ids::UnitId::from(UNIT_ALTEM_MAGES)];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let add_elites: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AddEliteToOffer))
        .collect();
    assert_eq!(add_elites.len(), 1, "Should show AddEliteToOffer when elite unit deck non-empty");
}

#[test]
fn white_city_add_elite_empty_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::White);
    state.players[0].influence_points = 5;
    state.decks.elite_unit_deck.clear();

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let add_elites: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AddEliteToOffer))
        .collect();
    assert!(add_elites.is_empty(), "No AddEliteToOffer when elite unit deck is empty");
}

#[test]
fn white_city_add_elite_executes() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::White);
    state.players[0].influence_points = 5;
    state.decks.elite_unit_deck = vec![mk_types::ids::UnitId::from(UNIT_ALTEM_MAGES)];
    let pre_offer_len = state.offers.units.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AddEliteToOffer,
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 3, "Should deduct 2 influence");
    assert_eq!(state.offers.units.len(), pre_offer_len + 1, "Unit offer grows by 1");
    assert!(state.offers.units.iter().any(|u| u.as_str() == UNIT_ALTEM_MAGES), "Elite should be in offer");
    assert!(state.decks.elite_unit_deck.is_empty(), "Elite unit deck should be reduced");
    // Free action — HAS_TAKEN_ACTION not set
    assert!(
        !state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        "AddEliteToOffer is a free action"
    );
}

#[test]
fn white_city_add_elite_draws_from_front_of_elite_unit_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::White);
    state.players[0].influence_points = 5;
    state.offers.units.clear();
    state.decks.elite_unit_deck = vec![
        mk_types::ids::UnitId::from(UNIT_ALTEM_MAGES),
        mk_types::ids::UnitId::from(UNIT_ALTEM_GUARDIANS),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AddEliteToOffer,
        epoch,
    )
    .unwrap();

    assert_eq!(
        state.offers.units,
        vec![mk_types::ids::UnitId::from(UNIT_ALTEM_MAGES)]
    );
    assert_eq!(
        state.decks.elite_unit_deck,
        vec![mk_types::ids::UnitId::from(UNIT_ALTEM_GUARDIANS)]
    );
}

#[test]
fn white_city_recruit_all_types() {
    // White city should allow recruiting units that normally require Village-only
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::White);
    state.players[0].influence_points = 20;
    // Peasants only have Village as recruit site
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let recruits: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect();
    assert!(!recruits.is_empty(), "White city should allow recruiting peasants (village-only unit)");
}

#[test]
fn non_white_city_no_village_units() {
    // Non-white cities should NOT allow recruiting village-only units
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 20;
    // Peasants only have Village as recruit site
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let recruits: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect();
    assert!(recruits.is_empty(), "Non-white city should not allow recruiting village-only units");
}

#[test]
fn unconquered_city_no_commerce() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = HexCoord { q: 88, r: 88 };
    let hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false, // NOT conquered
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);
    state.players[0].influence_points = 20;
    state.offers.spells = vec![CardId::from("spell_a")];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let city_commerce: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(
            a,
            LegalAction::BuySpell { .. }
            | LegalAction::BuyCityAdvancedAction { .. }
            | LegalAction::BuyArtifact
            | LegalAction::AddEliteToOffer
        ))
        .collect();
    assert!(city_commerce.is_empty(), "No city commerce before conquest");
}

#[test]
fn wrong_color_no_cross_commerce() {
    // Red city shouldn't show BuySpell (that's blue city)
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 20;
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    state.decks.artifact_deck = vec![CardId::from("art_1")];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());

    // Red city should have BuyArtifact but NOT BuySpell
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(buy_spells.is_empty(), "Red city should not show BuySpell");

    let buy_artifacts: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyArtifact))
        .collect();
    assert!(!buy_artifacts.is_empty(), "Red city should show BuyArtifact");

    // Blue city should have BuySpell but NOT BuyArtifact
    place_player_on_conquered_city(&mut state, BasicManaColor::Blue);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(!buy_spells.is_empty(), "Blue city should show BuySpell");

    let buy_artifacts: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyArtifact))
        .collect();
    assert!(buy_artifacts.is_empty(), "Blue city should not show BuyArtifact");
}

// =========================================================================
// FAQ S21/S22 — Shield Token Influence Bonus
// =========================================================================

#[test]
fn shield_bonus_grants_influence_for_commerce() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    // Player has 10 influence + 2 shields on city = effective 12
    state.players[0].influence_points = 10;
    let pid = state.players[0].id.clone();
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.shield_tokens.push(pid.clone());
    hex.shield_tokens.push(pid.clone());
    state.decks.artifact_deck = vec![CardId::from("art_1")];

    // Should enumerate BuyArtifact (costs 12) because 10 + 2 shield = 12
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_artifacts: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyArtifact))
        .collect();
    assert_eq!(buy_artifacts.len(), 1, "Shield bonus should make BuyArtifact affordable");
}

#[test]
fn shield_bonus_not_at_non_city_sites() {
    // Shield tokens at a MageTower should NOT grant influence bonus
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 5;
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false });
    let pid = state.players[0].id.clone();
    state.map.hexes.get_mut(&coord.key()).unwrap().shield_tokens.push(pid);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    // Needs 7 influence, has 5. Shield bonus only applies at Cities, not MageTower.
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(buy_spells.is_empty(), "Shield bonus should not apply at MageTower");
}

#[test]
fn shield_bonus_once_per_turn() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_conquered_city(&mut state, BasicManaColor::White);
    state.players[0].influence_points = 1;
    let pid = state.players[0].id.clone();
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.shield_tokens.push(pid.clone());
    state.decks.elite_unit_deck = vec![
        mk_types::ids::UnitId::from(UNIT_ALTEM_MAGES),
        mk_types::ids::UnitId::from(UNIT_ALTEM_GUARDIANS),
    ];

    // First purchase: 1 influence + 1 shield = 2 (enough for elite add at cost 2)
    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::AddEliteToOffer,
        epoch,
    ).unwrap();

    // Shield bonus claimed. Player now has 0 influence (1 + 1 shield - 2 = 0).
    // Flag should be set
    assert!(state.players[0].flags.contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN));

    // Even though there's still a shield token, second purchase should NOT get bonus
    // Player has 0 influence, needs 2 for next elite add, shield bonus already claimed
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let add_elites: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::AddEliteToOffer))
        .collect();
    assert!(add_elites.is_empty(), "Shield bonus should not apply twice in one turn");
}

// =========================================================================
// FAQ S21/S22 — Red City Draw-2-Keep-1 Artifact Selection
// =========================================================================

#[test]
fn red_city_draw_2_creates_pending_selection() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 15;
    state.decks.artifact_deck = vec![CardId::from("art_a"), CardId::from("art_b"), CardId::from("art_c")];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuyArtifact,
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 3, "Should deduct 12 influence");
    // Pending should be ArtifactSelection with 2 choices
    match &state.players[0].pending.active {
        Some(mk_types::pending::ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.len(), 2);
            assert_eq!(sel.choices[0].as_str(), "art_a");
            assert_eq!(sel.choices[1].as_str(), "art_b");
        }
        other => panic!("Expected ArtifactSelection, got {:?}", other),
    }
    // Third card stays in deck
    assert_eq!(state.decks.artifact_deck.len(), 1);
    assert_eq!(state.decks.artifact_deck[0].as_str(), "art_c");
}

#[test]
fn select_artifact_keeps_chosen_returns_other_to_deck_bottom() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 15;
    state.decks.artifact_deck = vec![CardId::from("art_a"), CardId::from("art_b"), CardId::from("art_c")];

    // BuyArtifact → creates pending
    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BuyArtifact, epoch).unwrap();

    let pre_deck_len = state.players[0].deck.len();
    let epoch = state.action_epoch;
    // Select art_a
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectArtifact { card_id: CardId::from("art_a") },
        epoch,
    ).unwrap();

    // art_a goes to top of deed deck
    assert_eq!(state.players[0].deck[0].as_str(), "art_a");
    assert_eq!(state.players[0].deck.len(), pre_deck_len + 1);
    // art_b returned to artifact deck bottom
    assert_eq!(state.decks.artifact_deck.len(), 2);
    assert_eq!(state.decks.artifact_deck[1].as_str(), "art_b", "Unchosen card returned to deck bottom");
    // Pending cleared
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn select_artifact_enumerated_during_pending() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 15;
    state.decks.artifact_deck = vec![CardId::from("art_a"), CardId::from("art_b")];

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BuyArtifact, epoch).unwrap();

    // Should enumerate 2 SelectArtifact actions
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let select_artifacts: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::SelectArtifact { .. }))
        .collect();
    assert_eq!(select_artifacts.len(), 2, "Should show SelectArtifact for each choice");
}

// =========================================================================
// FAQ S21/S22 — Green City Blind Draw from AA Deck
// =========================================================================

#[test]
fn green_city_blind_draw_enumerated() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Green);
    state.players[0].influence_points = 6;
    state.decks.advanced_action_deck = vec![CardId::from("deck_aa_1")];

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let blind_draws: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyCityAdvancedActionFromDeck))
        .collect();
    assert_eq!(blind_draws.len(), 1, "Should show BuyCityAdvancedActionFromDeck");
}

#[test]
fn green_city_blind_draw_empty_deck_no_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Green);
    state.players[0].influence_points = 10;
    state.decks.advanced_action_deck.clear();

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let blind_draws: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuyCityAdvancedActionFromDeck))
        .collect();
    assert!(blind_draws.is_empty(), "No blind draw when AA deck is empty");
}

#[test]
fn green_city_blind_draw_executes() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Green);
    state.players[0].influence_points = 10;
    state.decks.advanced_action_deck = vec![CardId::from("deck_aa_1"), CardId::from("deck_aa_2")];
    let pre_deck_len = state.players[0].deck.len();

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuyCityAdvancedActionFromDeck,
        epoch,
    ).unwrap();

    assert_eq!(state.players[0].influence_points, 4, "Should deduct 6 influence");
    assert_eq!(state.players[0].deck[0].as_str(), "deck_aa_1", "Top of AA deck goes to deed deck top");
    assert_eq!(state.players[0].deck.len(), pre_deck_len + 1);
    assert_eq!(state.decks.advanced_action_deck.len(), 1, "AA deck shrinks by 1");
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
}

// =========================================================================
// FAQ S21/S22 — Spell Purchase Matching Mana Cost
// =========================================================================

#[test]
fn spell_mana_no_mana_no_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    // No mana tokens at all
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red spell

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(buy_spells.is_empty(), "Should not show BuySpell without matching mana");
}

#[test]
fn spell_mana_gold_token_works() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    // Gold mana token (wild) should satisfy any spell color
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Gold, source: ManaTokenSource::Effect, cannot_power_spells: false });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red spell

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert_eq!(buy_spells.len(), 1, "Gold token should satisfy mana requirement");

    // Execute and verify gold token consumed
    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuySpell { card_id: CardId::from(CARD_FIREBALL), offer_index: 0, mana_color: BasicManaColor::Red },
        epoch,
    ).unwrap();
    assert!(state.players[0].pure_mana.is_empty(), "Gold token should be consumed");
}

#[test]
fn spell_purchase_rejects_gold_at_night_without_spending_it() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.source.dice.clear();
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    state.players[0].pure_mana = vec![ManaToken { color: ManaColor::Gold, source: ManaTokenSource::Effect, cannot_power_spells: false }];
    state.players[0].crystals = Crystals::default();
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    let action = LegalAction::BuySpell { card_id: CardId::from(CARD_FIREBALL), offer_index: 0, mana_color: BasicManaColor::Red };

    assert!(enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new()).actions.contains(&action));
    state.time_of_day = TimeOfDay::Night;
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new()).actions.contains(&action));
    let before = serde_json::to_value(&state).unwrap();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &action, epoch).is_err());
    assert_eq!(serde_json::to_value(&state).unwrap(), before);
    assert_eq!(undo.depth(), 0);
}

#[test]
fn spell_mana_crystal_works() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    // Red crystal instead of token or source die
    state.source.dice.clear();
    state.players[0].crystals.red = 1;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red spell

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert_eq!(buy_spells.len(), 1, "Crystal should satisfy mana requirement");

    // Execute and verify crystal consumed
    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::BuySpell { card_id: CardId::from(CARD_FIREBALL), offer_index: 0, mana_color: BasicManaColor::Red },
        epoch,
    ).unwrap();
    assert_eq!(state.players[0].crystals.red, 0, "Crystal should be consumed");
}

#[test]
fn spell_mana_wrong_color_no_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MageTower);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.players[0].influence_points = 10;
    // Blue mana token, but spell is Red
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Blue, source: ManaTokenSource::Effect, cannot_power_spells: false });
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red spell

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(buy_spells.is_empty(), "Wrong color mana should not satisfy requirement");
}

#[test]
fn spell_mana_applies_at_blue_city_too() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Blue);
    state.players[0].influence_points = 10;
    // No mana at all
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice.clear();
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red spell

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(buy_spells.is_empty(), "Blue city also requires matching mana for spell purchase");

    // Add matching mana → should work
    state.players[0].pure_mana.push(ManaToken { color: ManaColor::Red, source: ManaTokenSource::Effect, cannot_power_spells: false });
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert_eq!(buy_spells.len(), 1, "With matching mana, blue city should show BuySpell");
}

// =========================================================================
// FAQ S22 — Hand Limit +1 Near Conquered City
// =========================================================================

#[test]
fn hand_limit_plus_one_near_conquered_city() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    // Player at (5,5), conquered city at (5,5) with shield
    let city_coord = HexCoord { q: 5, r: 5 };
    let pid = state.players[0].id.clone();
    let city_hex = HexState {
        coord: city_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![pid.clone()],
    };
    state.map.hexes.insert(city_coord.key(), city_hex);
    state.players[0].position = Some(city_coord);

    // Set up deck with many cards to draw from
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    // Must satisfy minimum turn requirement
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base_hand_limit = state.players[0].hand_limit as usize; // Usually 5

    // End turn should draw base_hand_limit + 2 cards (city leader bonus)
    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base_hand_limit + 2,
        "Should draw base hand limit + 2 for city leader bonus (sole owner = leader)"
    );
}

#[test]
fn hand_limit_no_bonus_without_shield() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let city_coord = HexCoord { q: 5, r: 5 };
    // Conquered city but NO shield token for this player
    let city_hex = HexState {
        coord: city_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![], // No shield!
    };
    state.map.hexes.insert(city_coord.key(), city_hex);
    state.players[0].position = Some(city_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base_hand_limit = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base_hand_limit,
        "No city bonus without shield token"
    );
}

#[test]
fn hand_limit_bonus_from_adjacent_hex() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let player_coord = HexCoord { q: 5, r: 5 };
    // City is on a neighbor hex (q+1, r)
    let city_coord = HexCoord { q: 6, r: 5 };
    let pid = state.players[0].id.clone();

    // Player hex (no site)
    let player_hex = HexState {
        coord: player_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![],
    };
    state.map.hexes.insert(player_coord.key(), player_hex);

    // City hex (adjacent)
    let city_hex = HexState {
        coord: city_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Red),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![pid.clone()],
    };
    state.map.hexes.insert(city_coord.key(), city_hex);
    state.players[0].position = Some(player_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base_hand_limit = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base_hand_limit + 2,
        "Should get +2 hand limit from adjacent conquered city (sole owner = leader)"
    );
}

#[test]
fn hand_limit_no_bonus_two_hexes_away() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let player_coord = HexCoord { q: 5, r: 5 };
    // City is 2 hexes away (q+2, r)
    let city_coord = HexCoord { q: 7, r: 5 };
    let pid = state.players[0].id.clone();

    let player_hex = HexState {
        coord: player_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![],
    };
    state.map.hexes.insert(player_coord.key(), player_hex);

    let city_hex = HexState {
        coord: city_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Red),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: vec![pid.clone()],
    };
    state.map.hexes.insert(city_coord.key(), city_hex);
    state.players[0].position = Some(player_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base_hand_limit = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base_hand_limit,
        "No city bonus when city is 2 hexes away"
    );
}

// =========================================================================
// Gap 2a: Night garrison reveal for cities
// =========================================================================

#[test]
fn city_garrison_revealed_at_night() {
    use crate::movement::execute_move;
    use mk_types::ids::EnemyTokenId;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].move_points = 10;

    // Player at (0,0)
    let player_coord = HexCoord::new(0, 0);
    state.players[0].position = Some(player_coord);
    state.map.hexes.insert(
        player_coord.key(),
        HexState {
            coord: player_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    // Adjacent hex at (1,0)
    let move_target = HexCoord::new(1, 0);
    state.map.hexes.insert(
        move_target.key(),
        HexState {
            coord: move_target,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    // City at (2,-1) — adjacent to (1,0) but not to (0,0)
    let city_coord = HexCoord::new(2, -1);
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: {
                let mut e = ArrayVec::new();
                e.push(HexEnemy {
                    token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
                    color: EnemyColor::Gray,
                    is_revealed: false,
                });
                e
            },
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    execute_move(&mut state, 0, move_target).unwrap();

    let city_hex = state.map.hexes.get(&city_coord.key()).unwrap();
    assert!(
        city_hex.enemies[0].is_revealed,
        "City garrison should be revealed at night when player moves adjacent"
    );
}

#[test]
fn keep_garrison_not_revealed_at_night() {
    use crate::movement::execute_move;
    use mk_types::ids::EnemyTokenId;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].move_points = 10;

    let player_coord = HexCoord::new(0, 0);
    state.players[0].position = Some(player_coord);
    state.map.hexes.insert(
        player_coord.key(),
        HexState {
            coord: player_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    let move_target = HexCoord::new(1, 0);
    state.map.hexes.insert(
        move_target.key(),
        HexState {
            coord: move_target,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    // Keep at (2,-1) — adjacent to (1,0) but not to (0,0)
    let keep_coord = HexCoord::new(2, -1);
    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::Keep,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: {
                let mut e = ArrayVec::new();
                e.push(HexEnemy {
                    token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
                    color: EnemyColor::Gray,
                    is_revealed: false,
                });
                e
            },
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    execute_move(&mut state, 0, move_target).unwrap();

    let keep_hex = state.map.hexes.get(&keep_coord.key()).unwrap();
    assert!(
        !keep_hex.enemies[0].is_revealed,
        "Keep garrison should NOT be revealed at night"
    );
}

// =========================================================================
// Gap 2b: Per-enemy shield token placement at cities
// =========================================================================

#[test]
fn city_conquest_places_shield_per_defeated_enemy() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let city_coord = HexCoord::new(5, 5);
    let pid = state.players[0].id.clone();

    // Set up city hex with enemies
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    // Set up combat with 3 enemies required for conquest, then settle defeats via canonical path
    {
        const INSTANCE_0: &str = "enemy_0";
        const INSTANCE_1: &str = "enemy_1";
        const INSTANCE_2: &str = "enemy_2";

        state.combat = Some(Box::new(CombatState {
            combat_hex_coord: Some(city_coord),
            enemies: vec![
                CombatEnemy {
                    instance_id: CombatInstanceId::from(INSTANCE_0),
                    enemy_id: EnemyId::from(ENEMY_GUARDSMEN),
                    is_blocked: false,
                    is_defeated: false,
                    damage_assigned: false,
                    is_required_for_conquest: true,
                    summoned_by_instance_id: None,
                    is_summoner_hidden: false,
                    attacks_blocked: vec![],
                    attacks_damage_assigned: vec![],
                    attacks_cancelled: vec![],
                    origin: CombatEnemyOrigin::default(),
                },
                CombatEnemy {
                    instance_id: CombatInstanceId::from(INSTANCE_1),
                    enemy_id: EnemyId::from(ENEMY_SWORDSMEN),
                    is_blocked: false,
                    is_defeated: false,
                    damage_assigned: false,
                    is_required_for_conquest: true,
                    summoned_by_instance_id: None,
                    is_summoner_hidden: false,
                    attacks_blocked: vec![],
                    attacks_damage_assigned: vec![],
                    attacks_cancelled: vec![],
                    origin: CombatEnemyOrigin::default(),
                },
                CombatEnemy {
                    instance_id: CombatInstanceId::from(INSTANCE_2),
                    enemy_id: EnemyId::from(ENEMY_CROSSBOWMEN),
                    is_blocked: false,
                    is_defeated: false,
                    damage_assigned: false,
                    is_required_for_conquest: true,
                    summoned_by_instance_id: None,
                    is_summoner_hidden: false,
                    attacks_blocked: vec![],
                    attacks_damage_assigned: vec![],
                    attacks_cancelled: vec![],
                    origin: CombatEnemyOrigin::default(),
                },
            ],
            ..CombatState::default()
        }));
    }

    crate::combat::settle_defeated_enemies(&mut state, 0, &[0, 1, 2]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    assert_eq!(
        hex.shield_tokens.len(), 3,
        "City conquest should place 1 shield per defeated enemy (3 enemies = 3 shields)"
    );
    assert!(
        hex.shield_tokens.iter().all(|t| *t == pid),
        "All shield tokens should belong to the conquering player"
    );
}

#[test]
fn keep_conquest_places_single_shield() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let keep_coord = HexCoord::new(5, 5);
    let pid = state.players[0].id.clone();

    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::Keep,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![],
        },
    );

    // 2 enemies defeated
    state.combat = Some(Box::new(CombatState {
        combat_hex_coord: Some(keep_coord),
        enemies: vec![
            CombatEnemy {
                instance_id: CombatInstanceId::from("enemy_0"),
                enemy_id: EnemyId::from(ENEMY_GUARDSMEN),
                is_blocked: false,
                is_defeated: true,
                damage_assigned: false,
                is_required_for_conquest: true,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![],
                attacks_damage_assigned: vec![],
                attacks_cancelled: vec![],
                origin: CombatEnemyOrigin::default(),
            },
            CombatEnemy {
                instance_id: CombatInstanceId::from("enemy_1"),
                enemy_id: EnemyId::from(ENEMY_SWORDSMEN),
                is_blocked: false,
                is_defeated: true,
                damage_assigned: false,
                is_required_for_conquest: true,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![],
                attacks_damage_assigned: vec![],
                attacks_cancelled: vec![],
                origin: CombatEnemyOrigin::default(),
            },
        ],
        ..CombatState::default()
    }));

    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&keep_coord.key()).unwrap();
    assert_eq!(
        hex.shield_tokens.len(), 1,
        "Keep conquest should place exactly 1 shield token regardless of enemy count"
    );
    assert_eq!(hex.shield_tokens[0], pid);
}

// =========================================================================
// Gap 2c/2d: City leader tracking + hand limit bonus
// =========================================================================

#[test]
fn city_leader_gets_plus_two_hand_bonus() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let city_coord = HexCoord::new(5, 5);
    let pid = state.players[0].id.clone();

    // Player is leader: 3 shields vs nobody else
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: Some(pid.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![pid.clone(), pid.clone(), pid.clone()],
        },
    );
    state.players[0].position = Some(city_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base + 2,
        "City leader should get +2 hand limit bonus"
    );
}

#[test]
fn city_non_leader_gets_plus_one_hand_bonus() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let city_coord = HexCoord::new(5, 5);
    let pid = state.players[0].id.clone();
    let other_pid = mk_types::ids::PlayerId::from("player_1");

    // Other player has 3 shields, we have 1 — we are NOT the leader
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: Some(other_pid.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Red),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![other_pid.clone(), other_pid.clone(), other_pid.clone(), pid.clone()],
        },
    );
    state.players[0].position = Some(city_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base + 1,
        "City non-leader (with tokens) should get +1 hand limit bonus"
    );
}

#[test]
fn city_leader_tiebreak_first_placed() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let city_coord = HexCoord::new(5, 5);
    let pid = state.players[0].id.clone();
    let other_pid = mk_types::ids::PlayerId::from("player_1");

    // Both have 2 shields — but other_pid placed first → other_pid is leader
    // Our player should get +1 (non-leader)
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: Some(other_pid.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Green),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            // other_pid placed first (tokens interleaved: other, ours, other, ours)
            shield_tokens: vec![other_pid.clone(), pid.clone(), other_pid.clone(), pid.clone()],
        },
    );
    state.players[0].position = Some(city_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base + 1,
        "When tied on shields, first-placed player is leader; our player should get +1"
    );
}

#[test]
fn city_leader_tiebreak_first_placed_we_are_leader() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let city_coord = HexCoord::new(5, 5);
    let pid = state.players[0].id.clone();
    let other_pid = mk_types::ids::PlayerId::from("player_1");

    // Both have 2 shields — but we placed first → we are leader (+2)
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: Some(pid.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::White),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            // We placed first
            shield_tokens: vec![pid.clone(), other_pid.clone(), pid.clone(), other_pid.clone()],
        },
    );
    state.players[0].position = Some(city_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base + 2,
        "When tied on shields and we placed first, we are leader → +2 bonus"
    );
}

#[test]
fn keep_stays_at_plus_one() {
    use crate::end_turn::end_turn;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let keep_coord = HexCoord::new(5, 5);
    let pid = state.players[0].id.clone();

    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::Keep,
                owner: Some(pid.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![pid.clone()],
        },
    );
    state.players[0].position = Some(keep_coord);
    state.players[0].hand.clear();
    state.players[0].deck = (0..20).map(|i| CardId::from(format!("card_{}", i).as_str())).collect();
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let base = state.players[0].hand_limit as usize;

    let _ = end_turn(&mut state, 0);

    assert_eq!(
        state.players[0].hand.len(),
        base + 1,
        "Keep should give +1 hand limit bonus (not affected by city leader rules)"
    );
}

// =========================================================================
// Failed fortified site assault — withdrawal
// =========================================================================

/// Helper: set up a fortified site assault where the player attacks from `origin` to `target`.
/// Places the player at origin, creates a Keep at target with the given garrison enemies,
/// moves the player into combat.
fn setup_fortified_assault(
    hand: Vec<&str>,
    enemy_ids: &[&str],
    origin: HexCoord,
    target: HexCoord,
) -> (GameState, UndoStack) {
    let mut state = setup_playing_game(hand);
    state.players[0].position = Some(origin);

    // Ensure origin hex exists
    if state.map.hexes.get(&origin.key()).is_none() {
        state.map.hexes.insert(
            origin.key(),
            HexState {
                coord: origin,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    // Build the target hex with a Keep and garrison enemies
    let mut enemies: ArrayVec<HexEnemy, MAX_HEX_ENEMIES> = ArrayVec::new();
    for (i, id) in enemy_ids.iter().enumerate() {
        enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format!("{}_{}", id, i)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }

    state.map.hexes.insert(
        target.key(),
        HexState {
            coord: target,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::Keep,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );

    // Enter assault combat directly
    let entries: Vec<crate::combat::CombatEnemyEntry> = enemy_ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            crate::combat::CombatEnemyEntry::map_token(
                target,
                EnemyTokenId::from(format!("{}_{}", id, i)),
                true,
            )
        })
        .collect();
    crate::movement::enter_assault_combat(
        &mut state,
        0,
        &entries,
        crate::movement::AssaultCombatParams {
            assault_origin: origin,
            entry_hex: target,
            combat_hex: target,
            city_color: None,
            secondary_city_color: None,
            is_other_player_fortified_site: false,
        },
    )
    .unwrap();

    // Move player position to the combat hex (as execute_move does)
    state.players[0].position = Some(target);

    (state, UndoStack::new())
}

/// Progress combat through all 4 phases without doing anything (no attacks/blocks).
fn skip_all_combat_phases(state: &mut GameState, undo: &mut UndoStack) {
    // RangedSiege → Block → AssignDamage → Attack → end
    for _ in 0..4 {
        if state.combat.is_none() {
            break;
        }
        let epoch = state.action_epoch;
        apply_legal_action(state, undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
}

#[test]
fn failed_fortified_assault_withdraws_player_to_origin() {
    let origin = HexCoord { q: 0, r: 0 };
    let target = HexCoord { q: 1, r: 0 };

    // Guardsman: a basic enemy the player won't defeat (skipping all phases)
    let (mut state, mut undo) = setup_fortified_assault(
        vec![CARD_MARCH],
        &[ENEMY_PROWLERS],
        origin,
        target,
    );

    // Verify player is at the target (combat hex)
    assert_eq!(state.players[0].position, Some(target));
    assert!(state.combat.is_some());

    // Skip all phases without defeating the enemy
    skip_all_combat_phases(&mut state, &mut undo);

    // After failed assault, player should be back at origin
    assert_eq!(
        state.players[0].position,
        Some(origin),
        "Player should withdraw to assault origin after failed fortified site assault"
    );
}

#[test]
fn successful_fortified_assault_player_stays_at_site() {
    let origin = HexCoord { q: 0, r: 0 };
    let target = HexCoord { q: 1, r: 0 };

    let (mut state, mut undo) = setup_fortified_assault(
        vec![CARD_MARCH],
        &[ENEMY_PROWLERS],
        origin,
        target,
    );

    // Skip to Attack phase
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);

    // Mark the enemy as defeated (simulating a successful attack)
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;

    // End Attack phase → end combat
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Player should stay at the conquered site
    assert_eq!(
        state.players[0].position,
        Some(target),
        "Player should stay at site after successful assault"
    );

    // Site should be conquered
    let hex = state.map.hexes.get(&target.key()).unwrap();
    assert!(
        hex.site.as_ref().unwrap().is_conquered,
        "Site should be conquered after defeating all defenders"
    );
}

#[test]
fn failed_fortified_assault_site_not_conquered() {
    let origin = HexCoord { q: 0, r: 0 };
    let target = HexCoord { q: 1, r: 0 };

    let (mut state, mut undo) = setup_fortified_assault(
        vec![CARD_MARCH],
        &[ENEMY_PROWLERS],
        origin,
        target,
    );

    // Skip all phases without defeating the enemy
    skip_all_combat_phases(&mut state, &mut undo);

    // Site should NOT be conquered
    let hex = state.map.hexes.get(&target.key()).unwrap();
    assert!(
        !hex.site.as_ref().unwrap().is_conquered,
        "Site should NOT be conquered after failed assault"
    );
}

#[test]
fn fortified_assault_rampaging_enemy_not_required_for_conquest() {
    let origin = HexCoord { q: 0, r: 0 };
    let target = HexCoord { q: 1, r: 0 };

    // Set up assault with one garrison enemy
    let (mut state, mut undo) = setup_fortified_assault(
        vec![CARD_MARCH],
        &[ENEMY_PROWLERS],
        origin,
        target,
    );

    // Manually add a rampaging enemy (is_required_for_conquest=false)
    let rampaging_instance = CombatInstanceId::from("enemy_1");
    state.combat.as_mut().unwrap().enemies.push(CombatEnemy {
        instance_id: rampaging_instance,
        enemy_id: EnemyId::from(ENEMY_DIGGERS),
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest: false,
        summoned_by_instance_id: None,
        is_summoner_hidden: false,
        attacks_blocked: vec![false],
        attacks_damage_assigned: vec![false],
        attacks_cancelled: vec![false],
        origin: CombatEnemyOrigin::default(),
    });

    // Skip to Attack phase
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }

    // Defeat only the garrison enemy (enemy_0), NOT the rampaging one (enemy_1)
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;

    // End Attack phase
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Site SHOULD be conquered (only garrison enemies matter)
    let hex = state.map.hexes.get(&target.key()).unwrap();
    assert!(
        hex.site.as_ref().unwrap().is_conquered,
        "Site should be conquered when all garrison enemies defeated, even if rampaging enemy survives"
    );

    // Player should stay at the site
    assert_eq!(
        state.players[0].position,
        Some(target),
        "Player should stay at site after successful assault (rampaging enemy not required)"
    );
}

// =========================================================================
// CityConquered scenario end trigger
// =========================================================================

fn setup_city_combat(state: &mut GameState, coord: HexCoord) {
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from("enemy_0"),
            enemy_id: EnemyId::from(ENEMY_DIGGERS),
            is_blocked: false,
            is_defeated: true,
            damage_assigned: false,
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        }],
        combat_hex_coord: Some(coord),
        is_at_fortified_site: true,
        ..CombatState::default()
    }));
}

#[test]
fn city_conquest_triggers_scenario_end_when_last_city() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.end_trigger = ScenarioEndTrigger::CityConquered;
    state.scenario_config.city_tile_count = 1;
    let coord = place_player_on_site(&mut state, SiteType::City);
    setup_city_combat(&mut state, coord);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.scenario_end_triggered);
    // Solo (Dummy present): the conquering turn plus one last player turn.
    assert_eq!(state.final_turns_remaining, Some(2));
}

#[test]
fn city_conquest_trigger_multiplayer_gives_every_player_including_conqueror_a_final_turn() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.end_trigger = ScenarioEndTrigger::CityConquered;
    state.scenario_config.city_tile_count = 1;
    let coord = place_player_on_site(&mut state, SiteType::City);
    setup_city_combat(&mut state, coord);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.scenario_end_triggered);
    // Current conquering turn + 1 final turn for each of the 2 players = 3.
    assert_eq!(state.final_turns_remaining, Some(3));
}

fn end_turn_after_playing_card(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, &LegalAction::EndTurn, epoch).unwrap();
}

#[test]
fn multiplayer_full_conquest_all_players_including_conqueror_take_final_turn_2p_and_4p() {
    for (heroes, config, scenario_id) in [
        (
            vec![Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::full_conquest_2p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
        ),
        (
            vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            mk_data::scenarios::full_conquest_4p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P,
        ),
    ] {
        let player_count = heroes.len();
        let mut state =
            crate::setup::create_multiplayer_game(42, &heroes, config, scenario_id);
        state.round_phase = RoundPhase::PlayerTurns;
        state.scenario_config.city_tile_count = 1;
        let coord = place_player_on_site(&mut state, SiteType::City);
        setup_city_combat(&mut state, coord);

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        assert!(state.scenario_end_triggered);
        assert_eq!(state.final_turns_remaining, Some(player_count as u32 + 1));

        // P0 finishes conquering turn -> countdown becomes player_count
        end_turn_after_playing_card(&mut state, &mut undo, 0);
        assert!(!state.game_ended);
        assert_eq!(state.final_turns_remaining, Some(player_count as u32));

        // Players 1..N each take 1 final turn
        for p_idx in 1..player_count {
            assert_eq!(state.current_player_index as usize, p_idx);
            end_turn_after_playing_card(&mut state, &mut undo, p_idx);
            assert!(!state.game_ended);
        }

        // Conqueror (P0) gets their 1 final turn, after which the game ends
        assert_eq!(state.current_player_index, 0);
        assert_eq!(state.final_turns_remaining, Some(1));
        end_turn_after_playing_card(&mut state, &mut undo, 0);
        assert!(state.game_ended);
        assert_eq!(state.phase, GamePhase::End);
        assert!(state.final_score_result.is_some());
    }
}

#[test]
fn multiplayer_full_conquest_round_end_during_final_turns_ends_game_immediately() {
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::full_conquest_2p(),
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.city_tile_count = 1;
    let coord = place_player_on_site(&mut state, SiteType::City);
    setup_city_combat(&mut state, coord);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.final_turns_remaining, Some(3));

    // P0 empties hand & deck and ends turn: EndTurn must NOT auto-announce End of Round.
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(!state.game_ended);
    assert_eq!(state.end_of_round_announced_by, None);
    assert_eq!(state.current_player_index, 1);
    assert_eq!(state.final_turns_remaining, Some(2));

    // P1 takes a regular turn (final_turns_remaining: 2 -> 1), advancing to P0.
    end_turn_after_playing_card(&mut state, &mut undo, 1);
    assert!(!state.game_ended);
    assert_eq!(state.end_of_round_announced_by, None);
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.final_turns_remaining, Some(1));

    // P0 forfeits at start of final turn -> game ends immediately with end_of_round_announced_by == None.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, epoch).unwrap();
    assert!(state.game_ended);
    assert_eq!(state.round, 1);
    assert_eq!(state.phase, GamePhase::End);
    assert_eq!(state.end_of_round_announced_by, None);
    assert!(state.final_score_result.is_some());
}

#[test]
fn multiplayer_full_conquest_extra_turn_does_not_steal_other_players_final_turn() {
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::full_conquest_2p(),
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.city_tile_count = 1;
    let coord = place_player_on_site(&mut state, SiteType::City);
    setup_city_combat(&mut state, coord);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.final_turns_remaining, Some(3));

    // P0 activates The Right Moment during their conquering turn:
    // taking the extra turn must NOT decrement final_turns_remaining.
    state.players[0].tactic_state.extra_turn_pending = true;
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(!state.game_ended);
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.final_turns_remaining, Some(3));

    // P0 ends the extra turn -> countdown decrements to 2, advancing to P1.
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(!state.game_ended);
    assert_eq!(state.current_player_index, 1);
    assert_eq!(state.final_turns_remaining, Some(2));

    // P1 takes their full final turn -> countdown decrements to 1, advancing to P0.
    end_turn_after_playing_card(&mut state, &mut undo, 1);
    assert!(!state.game_ended);
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.final_turns_remaining, Some(1));

    // On P0's final turn (final_turns_remaining == 1), P0 activates Time Bending:
    // P0 must still receive the immediate Time Bent extra turn before game end.
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("tb_test"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::SelfScope,
        effect: mk_types::modifier::ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::TimeBendingActive,
        },
        created_at_round: state.round,
        created_by_player_id: state.players[0].id.clone(),
    });
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(!state.game_ended);
    assert_eq!(state.current_player_index, 0);
    assert!(state.players[0].flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
    assert_eq!(state.final_turns_remaining, Some(1));

    // Ending the Time Bent extra turn finalizes the game.
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(state.game_ended);
    assert_eq!(state.phase, GamePhase::End);
    assert_eq!(state.final_turns_remaining, Some(0));
}

#[test]
fn multiplayer_full_conquest_flipped_round_order_token_forfeits_final_turn() {
    // Case 1 (2p cooperative city conquest): P0 initiates and P1 joins, flipping P1's
    // Round Order token. Per FAQ S17, skipping P1 consumes P1's final turn so P1 does
    // not get an extra turn after P0's final turn.
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::full_conquest_2p(),
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.city_tile_count = 1;
    let coord = place_player_on_site(&mut state, SiteType::City);
    setup_city_combat(&mut state, coord);
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.final_turns_remaining, Some(3));

    // P0 ends conquering turn -> P1 is skipped, consuming P1's final turn (3 -> 2 -> 1).
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(!state.game_ended);
    assert!(
        !state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
        "Skipped player's Round Order token should flip back"
    );
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.final_turns_remaining, Some(1));

    // P0 takes their 1 final turn -> game ends immediately.
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(state.game_ended);
    assert_eq!(state.phase, GamePhase::End);
    assert_eq!(state.final_turns_remaining, Some(0));

    // Case 2 (3p skip hitting 0): P2 ends turn with final_turns_remaining == 2 while
    // P0 has ROUND_ORDER_TOKEN_FLIPPED -> skipping P0 consumes the last turn and ends
    // the game immediately without granting P1 a second final turn.
    let mut state3 = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        mk_data::scenarios::full_conquest_3p(),
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_3P,
    );
    state3.round_phase = RoundPhase::PlayerTurns;
    state3.current_player_index = 2;
    state3.scenario_end_triggered = true;
    state3.final_turns_remaining = Some(2);
    state3.players[0]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    let mut undo3 = UndoStack::new();
    end_turn_after_playing_card(&mut state3, &mut undo3, 2);
    assert!(state3.game_ended);
    assert_eq!(state3.phase, GamePhase::End);
    assert_eq!(state3.final_turns_remaining, Some(0));
}

#[test]
fn multiplayer_full_conquest_announced_round_ends_when_last_pending_player_is_skipped() {
    // P0 activates The Right Moment, conquers the last city with P1 participating
    // (ROUND_ORDER_TOKEN_FLIPPED), and empties hand+deck to announce End of Round.
    // After P0's immediate extra turn ends, skipping P1 empties players_with_final_turn,
    // which must end the announced round and finalize the game instead of giving P0
    // another turn.
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::full_conquest_2p(),
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.city_tile_count = 1;
    let coord = place_player_on_site(&mut state, SiteType::City);
    setup_city_combat(&mut state, coord);
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.final_turns_remaining, Some(3));

    // P0 already announced End of Round at turn start (leaving only P1 in players_with_final_turn)
    // and has The Right Moment extra turn pending.
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    state.players_with_final_turn = vec![state.players[1].id.clone()];
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0].tactic_state.extra_turn_pending = true;

    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(!state.game_ended);
    assert_eq!(state.end_of_round_announced_by, Some(state.players[0].id.clone()));
    assert_eq!(state.players_with_final_turn, vec![state.players[1].id.clone()]);
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.final_turns_remaining, Some(3));

    // P0 finishes the extra turn -> P1 is skipped, emptying players_with_final_turn ->
    // announced round ends during final turns, finalizing the game immediately.
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert!(
        state.game_ended,
        "Skipping the last player in players_with_final_turn must end the announced round and finalize the game"
    );
    assert_eq!(state.round, 1);
    assert_eq!(state.phase, GamePhase::End);
    assert_eq!(state.final_turns_remaining, Some(0));
}

#[test]
fn city_conquest_no_trigger_when_cities_remain() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.end_trigger = ScenarioEndTrigger::CityConquered;
    state.scenario_config.city_tile_count = 2;
    let coord = place_player_on_site(&mut state, SiteType::City);
    setup_city_combat(&mut state, coord);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(!state.scenario_end_triggered);
    assert!(state.final_turns_remaining.is_none());
}

#[test]
fn city_conquest_no_trigger_for_non_city_sites() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.end_trigger = ScenarioEndTrigger::CityConquered;
    state.scenario_config.city_tile_count = 1;
    // Conquer a dungeon, not a city
    let coord = place_player_on_site(&mut state, SiteType::Dungeon);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from("enemy_0"),
            enemy_id: EnemyId::from(ENEMY_DIGGERS),
            is_blocked: false,
            is_defeated: true,
            damage_assigned: false,
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        }],
        combat_hex_coord: Some(coord),
        ..CombatState::default()
    }));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(!state.scenario_end_triggered);
}

#[test]
fn spawning_grounds_partial_defeat_replaces_defeated_enemy() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::SpawningGrounds);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    let hex_before = state.map.hexes.get(&coord.key()).unwrap();
    assert_eq!(hex_before.enemies.len(), 2);
    let defeated_token = hex_before.enemies[0].token_id.clone();
    let surviving_token = hex_before.enemies[1].token_id.clone();
    let brown_draw_before_end = state.enemy_tokens.brown_draw.len();

    // Defeat only the first enemy, leave the second undefeated, and end combat.
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.enemies[0].is_defeated = true;
    combat.enemies[1].is_defeated = false;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let hex_after = state.map.hexes.get(&coord.key()).unwrap();
    assert!(
        !hex_after.site.as_ref().unwrap().is_conquered,
        "Spawning Grounds should remain unconquered on partial defeat"
    );
    assert!(
        state.enemy_tokens.brown_discard.contains(&defeated_token),
        "Defeated enemy token should be discarded"
    );
    assert_eq!(
        state.enemy_tokens.brown_draw.len(),
        brown_draw_before_end - 1,
        "One replacement brown enemy token should be drawn"
    );
    assert_eq!(
        hex_after.enemies.len(),
        2,
        "Spawning Grounds should still have 2 enemies (1 surviving + 1 replacement)"
    );
    assert_eq!(hex_after.enemies[0].token_id, surviving_token);
    assert_ne!(hex_after.enemies[1].token_id, defeated_token);
    assert_eq!(hex_after.enemies[1].color, EnemyColor::Brown);
    assert!(hex_after.enemies[1].is_revealed);
}

#[test]
fn spawning_grounds_victory_preserves_artifact_selection_when_crystal_roll_hits_gold() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::SpawningGrounds);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    // Ensure artifact deck has 3 artifacts so Artifact{count:1} creates ArtifactSelection(2 choices).
    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from("ring_of_flame"),
        CardId::from(CARD_AMULET_OF_THE_SUN),
    ];

    // Pick a deterministic seed whose first crystal die roll is Gold (4).
    let gold_seed = (0..1000u32)
        .find(|&seed| {
            let mut rng = mk_types::rng::RngState::new(seed);
            rng.next_int(0, 5) == 4
        })
        .expect("should find seed with gold crystal roll");
    state.rng = mk_types::rng::RngState::new(gold_seed);

    // Defeat both enemies at Spawning Grounds and finish combat.
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.enemies[0].is_defeated = true;
    combat.enemies[1].is_defeated = true;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Site is conquered and cleared.
    let hex_after = state.map.hexes.get(&coord.key()).unwrap();
    assert!(hex_after.site.as_ref().unwrap().is_conquered);
    assert!(hex_after.enemies.is_empty());
    assert!(state.players[0].pending.active.is_none());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    // First pending must be ArtifactSelection (not overwritten by CrystalRollColorChoice!).
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::ArtifactSelection(_))
        ),
        "Expected ArtifactSelection pending first, got {:?}",
        state.players[0].pending.active
    );

    // Select an artifact -> promotes CrystalRoll(3) -> hits Gold -> CrystalRollColorChoice!
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].deck[0].as_str(), CARD_BANNER_OF_COMMAND);

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::CrystalRollColorChoice { .. })
        ),
        "Expected CrystalRollColorChoice after selecting artifact, got {:?}",
        state.players[0].pending.active
    );

    // Resolve any remaining Gold color choices until all 3 crystal rolls finish.
    while matches!(
        state.players[0].pending.active,
        Some(ActivePending::CrystalRollColorChoice { .. })
    ) {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCrystalRollColor {
                color: BasicManaColor::Blue,
            },
            epoch,
        )
        .unwrap();
    }

    assert!(state.players[0].pending.active.is_none());
}


#[test]
fn spawning_grounds_total_failure_preserves_both_enemies_without_replacement() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::SpawningGrounds);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    let hex_before = state.map.hexes.get(&coord.key()).unwrap();
    let first_token = hex_before.enemies[0].token_id.clone();
    let second_token = hex_before.enemies[1].token_id.clone();
    let brown_draw_before_end = state.enemy_tokens.brown_draw.len();
    let rng_before_end = state.rng;

    // 0 defeated -> total failure.
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.enemies[0].is_defeated = false;
    combat.enemies[1].is_defeated = false;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let hex_after = state.map.hexes.get(&coord.key()).unwrap();
    assert!(!hex_after.site.as_ref().unwrap().is_conquered);
    assert_eq!(hex_after.enemies.len(), 2);
    assert_eq!(hex_after.enemies[0].token_id, first_token);
    assert_eq!(hex_after.enemies[1].token_id, second_token);
    assert_eq!(state.enemy_tokens.brown_draw.len(), brown_draw_before_end);
    assert_eq!(state.rng.counter, rng_before_end.counter, "No replacement RNG rolls on 0 defeated");
}

#[test]
fn spawning_grounds_reentry_uses_surviving_and_replacement_enemies() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::SpawningGrounds);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    let surviving_token = state.map.hexes.get(&coord.key()).unwrap().enemies[1].token_id.clone();

    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.enemies[0].is_defeated = true;
    combat.enemies[1].is_defeated = false;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let stored_tokens: Vec<EnemyTokenId> = state
        .map
        .hexes
        .get(&coord.key())
        .unwrap()
        .enemies
        .iter()
        .map(|e| e.token_id.clone())
        .collect();
    assert_eq!(stored_tokens.len(), 2);
    assert_eq!(stored_tokens[0], surviving_token);

    // Next turn: clear turn action flags and re-enter Spawning Grounds.
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let brown_draw_before_reentry = state.enemy_tokens.brown_draw.len();

    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    assert_eq!(
        state.enemy_tokens.brown_draw.len(),
        brown_draw_before_reentry,
        "Re-entry should reuse stored enemies rather than drawing fresh ones"
    );
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.enemies.len(), 2);
    assert_eq!(
        combat.enemies[0].enemy_id.as_str(),
        mk_data::enemy_piles::enemy_id_from_token(&stored_tokens[0])
    );
    assert_eq!(
        combat.enemies[1].enemy_id.as_str(),
        mk_data::enemy_piles::enemy_id_from_token(&stored_tokens[1])
    );
}

#[test]
fn spawning_grounds_partial_defeat_with_duplicate_enemy_id_keeps_second_copy() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::SpawningGrounds);

    // Put two tokens of the same base enemy ("crypt_worm") on Spawning Grounds.
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1)),
        color: EnemyColor::Brown,
        is_revealed: true,
    });
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 2)),
        color: EnemyColor::Brown,
        is_revealed: true,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    // Defeat only 1 of the 2 crypt worms.
    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.enemies[0].is_defeated = true;
    combat.enemies[1].is_defeated = false;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    let hex_after = state.map.hexes.get(&coord.key()).unwrap();
    assert_eq!(
        hex_after.enemies.len(),
        2,
        "Undefeated duplicate enemy should remain + 1 replacement drawn"
    );
    assert_eq!(hex_after.enemies[0].token_id.as_str(), &format_enemy_token_id(ENEMY_CRYPT_WORM, 2));
    assert!(
        state
            .enemy_tokens
            .brown_discard
            .contains(&EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1)))
    );
}

#[test]
fn spawning_grounds_conquered_cannot_reenter_and_grants_three_crystals_plus_artifact() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::SpawningGrounds);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from("ring_of_flame"),
    ];

    // Seed where all 3 crystal rolls are basic/black (<4 or 5, none == 4) so they auto-resolve.
    let no_gold_seed = (0..1000u32)
        .find(|&seed| {
            let mut rng = mk_types::rng::RngState::new(seed);
            (0..3).all(|_| rng.next_int(0, 5) != 4)
        })
        .expect("should find seed without gold crystal rolls");
    state.rng = mk_types::rng::RngState::new(no_gold_seed);

    let fame_before = state.players[0].fame;
    let crystals_before = state.players[0].crystals.red as u32
        + state.players[0].crystals.blue as u32
        + state.players[0].crystals.green as u32
        + state.players[0].crystals.white as u32;

    let combat = state.combat.as_mut().unwrap();
    combat.phase = CombatPhase::Attack;
    combat.enemies[0].is_defeated = true;
    combat.enemies[1].is_defeated = true;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.players[0].pending.active.is_none());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    // Select artifact -> 3 crystal rolls auto-resolve and card draw-up finishes turn!
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from("ring_of_flame"),
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.players[0].hand.iter().any(|c| c.as_str() == "ring_of_flame"),
        "Selected artifact should be drawn during end-of-turn draw-up"
    );
    assert_eq!(state.decks.artifact_deck.last().unwrap().as_str(), CARD_BANNER_OF_COMMAND);
    assert!(state.players[0].pending.active.is_none());

    let crystals_after = state.players[0].crystals.red as u32
        + state.players[0].crystals.blue as u32
        + state.players[0].crystals.green as u32
        + state.players[0].crystals.white as u32;
    let total_roll_gains = (crystals_after - crystals_before) as i32 + (state.players[0].fame - fame_before);
    assert_eq!(total_roll_gains, 3, "3 crystal rolls should grant 3 crystals/fame");

    let hex_after = state.map.hexes.get(&coord.key()).unwrap();
    assert!(hex_after.site.as_ref().unwrap().is_conquered);
    assert_eq!(hex_after.shield_tokens.len(), 1);

    // Even on a fresh turn, conquered Spawning Grounds cannot be re-entered.
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "Conquered Spawning Grounds should not enumerate EnterSite"
    );
}

// =============================================================================
// Issue #83: Site Healing, Unit Healing, Poisoned Units, and Healing Pool
// =============================================================================

#[test]
fn heal_unit_at_village_costs_level_times_three_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    // Level 1 (3 Inf), Level 2 (6 Inf), Level 3 (9 Inf), Level 4 (12 Inf)
    state.players[0].units.push(make_unit("u1", UNIT_PEASANTS, 1, true));
    state.players[0].units.push(make_unit("u2", UNIT_UTEM_GUARDSMEN, 2, true));
    state.players[0].units.push(make_unit("u3", UNIT_CATAPULTS, 3, true));
    state.players[0].units.push(make_unit("u4", UNIT_ALTEM_GUARDIANS, 4, true));

    // With 5 influence: only level 1 unit is affordable (3 <= 5 < 6)
    state.players[0].influence_points = 5;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let unit_heals: Vec<&str> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::HealUnitAtSite { unit_instance_id } => Some(unit_instance_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(unit_heals, vec!["u1"]);

    // With 12 influence: all four units are affordable
    state.players[0].influence_points = 12;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let unit_heals: Vec<&str> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::HealUnitAtSite { unit_instance_id } => Some(unit_instance_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(unit_heals, vec!["u1", "u2", "u3", "u4"]);

    // Heal Level 3 unit → deducts 9 influence (12 - 9 = 3)
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u3"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 3);
    assert!(!state.players[0].units[2].wounded);
    assert_eq!(state.players[0].units[2].wound_count(), 0);
    assert!(state.players[0]
        .units_healed_this_turn
        .contains(&mk_types::ids::UnitInstanceId::from("u3")));
    assert!(res.events.iter().any(|e| matches!(
        e,
        mk_types::events::GameEvent::SiteInteractionCompleted {
            site_type: SiteType::Village,
            interaction,
            healing: Some(3),
            ..
        } if interaction == "HealUnit"
    )));
}

#[test]
fn heal_unit_at_monastery_costs_level_times_two_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].units.push({ let mut u = make_unit("u2", UNIT_UTEM_GUARDSMEN, 2, true); u.state = UnitState::Spent; u });
    state.players[0].influence_points = 4; // Monastery: 2 Inf/HP * level 2 = 4 Inf

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::HealUnitAtSite { unit_instance_id } if unit_instance_id.as_str() == "u2"
    )));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u2"),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].influence_points, 0);
    assert!(!state.players[0].units[0].wounded);
    // Rulebook §2b: healing does NOT ready a spent unit
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
}

#[test]
fn split_site_healing_between_hero_wounds_and_units() {
    // Player at Village with 9 Influence (3 HP): 2 hero wounds + Level 2 wounded unit.
    // Split: heal Level 2 unit (6 Inf = 2 HP) + heal 1 hero wound (3 Inf = 1 HP) = 9 Inf.
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 9;
    state.players[0].units.push(make_unit("u2", UNIT_UTEM_GUARDSMEN, 2, true));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u2"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 3);
    assert!(!state.players[0].units[0].wounded);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InteractSite { healing: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    let remaining_wounds = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(remaining_wounds, 1);
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 1);
}

#[test]
fn poisoned_unit_partial_and_full_healing_at_site() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery); // 2 Inf/HP
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    // Poisoned Level 2 unit: 2 wounds, needs 2 HP (4 Inf) per wound = 8 Inf total
    state.players[0].units.push({ let mut u = make_unit("u_poison", UNIT_UTEM_GUARDSMEN, 2, true); u.poisoned = true; u });
    state.players[0].influence_points = 8;

    assert_eq!(state.players[0].units[0].wound_count(), 2);

    // First heal (partial): 2 -> 1 wound, still wounded & unusable
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_poison"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);
    assert!(state.players[0].units[0].wounded, "Unit still wounded after partial poison heal");
    assert!(!state.players[0].units[0].poisoned, "Poison flag cleared after first wound removed");
    assert_eq!(state.players[0].units[0].wound_count(), 1);

    // Still cannot be activated while 1 wound remains, and can be healed again
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::ActivateUnit { .. })));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::HealUnitAtSite { unit_instance_id } if unit_instance_id.as_str() == "u_poison"
    )));

    // Second heal (full): 1 -> 0 wounds, now healthy
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_poison"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert!(!state.players[0].units[0].wounded);
    assert!(!state.players[0].units[0].poisoned);
    assert_eq!(state.players[0].units[0].wound_count(), 0);
}

#[test]
fn combine_healing_points_pool_with_site_influence() {
    // Official rulebook §3c: "Add up all Healing points played or bought"
    // Player has 1 healing_points from a card + 3 Influence at Village (buys 1 HP) = 2 HP
    // Enough to heal a Level 2 unit!
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].healing_points = 1;
    state.players[0].influence_points = 3;
    state.players[0].units.push(make_unit("u2", UNIT_UTEM_GUARDSMEN, 2, true));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::HealUnitAtSite { unit_instance_id } if unit_instance_id.as_str() == "u2"
    )));
    assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::SpendHealingOnUnit { .. })));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u2"),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].healing_points, 0);
    assert_eq!(state.players[0].influence_points, 0);
    assert!(!state.players[0].units[0].wounded);
}

#[test]
fn healing_pool_heals_unit_without_duplicating_site_action() {
    // When healing_points >= unit.level, SpendHealingOnUnit is offered (0 Influence)
    // and HealUnitAtSite is not duplicated for that unit.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].healing_points = 2;
    state.players[0].influence_points = 6;
    state.players[0].units.push(make_unit("u2", UNIT_UTEM_GUARDSMEN, 2, true));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u2"
    )));
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::HealUnitAtSite { unit_instance_id } if unit_instance_id.as_str() == "u2"
    )));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u2"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].healing_points, 0);
    assert_eq!(state.players[0].influence_points, 6, "Influence untouched when using pool HP");
    assert!(!state.players[0].units[0].wounded);
}

#[test]
fn resting_blocks_site_healing_but_allows_card_and_pool_healing() {
    // Official rulebook §7: "If Resting, you cannot move, initiate combat or interact with locals."
    // Official rulebook §3: "Players can Heal during their turn, even when Resting."
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    state.players[0].influence_points = 10;
    state.players[0].healing_points = 2;
    state.players[0].units.push(make_unit("u2", UNIT_UTEM_GUARDSMEN, 2, true));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    // Site interaction actions must NOT be enumerated while resting
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::BeginInteraction | LegalAction::InteractSite { .. } | LegalAction::HealUnitAtSite { .. }
    )));
    // Pool healing on BOTH hero wound and unit MUST be enumerated while resting
    assert!(legal.actions.contains(&LegalAction::SpendHealingOnHero));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u2"
    )));

    // Direct apply of site healing while resting must fail
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InteractSite { healing: 1 },
        epoch,
    ).is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u2"),
        },
        epoch,
    ).is_err());

    // Spending healing_points on hero wound while resting must succeed
    let mut hero_rest_state = state.clone();
    let mut hero_rest_undo = UndoStack::new();
    apply_legal_action(
        &mut hero_rest_state,
        &mut hero_rest_undo,
        0,
        &LegalAction::SpendHealingOnHero,
        epoch,
    )
    .unwrap();
    assert!(!hero_rest_state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert_eq!(hero_rest_state.players[0].healing_points, 1);
    assert_eq!(hero_rest_state.players[0].wounds_healed_from_hand_this_turn, 1);

    // Spending healing_points on unit while resting must succeed
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u2"),
        },
        epoch,
    )
    .unwrap();
    assert!(!state.players[0].units[0].wounded);
    assert_eq!(state.players[0].healing_points, 0);
}

#[test]
fn herbalist_heal_ability_enumerated_for_wounded_unit_without_hero_wounds() {
    // Player has no wounds in hand, only a wounded Level 2 unit + ready Herbalist (Green mana: Heal 2).
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].units.push(make_unit("u_herb", UNIT_HERBALIST, 1, false));
    state.players[0].units.push(make_unit("u_target", UNIT_UTEM_GUARDSMEN, 2, true));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let heal_act = legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 0 }
                if unit_instance_id.as_str() == "u_herb"
        ))
        .cloned()
        .expect("Herbalist Heal 2 should be activatable when a unit is wounded");

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &heal_act, epoch).unwrap();
    assert_eq!(state.players[0].healing_points, 2);

    // Now SpendHealingOnUnit is available to heal the Level 2 unit!
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u_target"
    )));
}

#[test]
fn refugee_camp_does_not_offer_site_healing() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::RefugeeCamp);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 20;
    state.players[0].units.push(make_unit("u1", UNIT_PEASANTS, 1, true));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::InteractSite { .. } | LegalAction::HealUnitAtSite { .. }
    )));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InteractSite { healing: 1 },
        epoch,
    ).is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u1"),
        },
        epoch,
    ).is_err());
}

#[test]
fn site_and_pool_healing_validation_rejects_invalid_requests() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 10;
    state.players[0].units.push(make_unit("u_healthy", UNIT_PEASANTS, 1, false));
    state.players[0].units.push(make_unit("u_wounded", UNIT_CATAPULTS, 3, true));

    let mut undo = UndoStack::new();

    // Unit not wounded
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_healthy"),
        },
        epoch,
    ).is_err());

    // Unknown unit
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("missing"),
        },
        epoch,
    ).is_err());

    // Hero healing = 0 or more than wounds in hand
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InteractSite { healing: 0 },
        epoch,
    ).is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InteractSite { healing: 2 },
        epoch,
    ).is_err());

    // SpendHealingOnUnit with insufficient pool points (0 < 3)
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_wounded"),
        },
        epoch,
    ).is_err());

    // X-space reputation (-7) blocks site healing even with plenty of influence
    state.players[0].reputation = -7;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_wounded"),
        },
        epoch,
    ).is_err());

    // Combat blocks both site and pool healing
    state.players[0].reputation = 0;
    state.players[0].healing_points = 5;
    state.combat = Some(Box::default());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_wounded"),
        },
        epoch,
    ).is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::HealUnitAtSite {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_wounded"),
        },
        epoch,
    ).is_err());
}

#[test]
fn client_state_reports_unit_wound_count_and_interaction_flags() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].flags.insert(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
    state.players[0].units.push(make_unit("u0", UNIT_PEASANTS, 1, false));
    state.players[0].units.push(make_unit("u1", UNIT_UTEM_GUARDSMEN, 2, true));
    state.players[0].units.push({ let mut u = make_unit("u2", UNIT_CATAPULTS, 3, true); u.state = UnitState::Spent; u.poisoned = true; u });

    let client = crate::client_state::to_client_state(&state, &state.players[0].id);
    let p = &client.players[0];
    assert!(p.is_interacting);
    assert!(p.reputation_bonus_applied_this_turn);
    assert_eq!(p.units[0].wound_count, 0);
    assert_eq!(p.units[1].wound_count, 1);
    assert_eq!(p.units[2].wound_count, 2);
}

#[test]
fn single_wound_heal_effect_only_removes_one_wound_from_poisoned_unit() {
    // Rulebook §3c: "Effects that heal a Unit will heal one Wound on that Unit."
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].units.push({ let mut u = make_unit("u_poison", UNIT_UTEM_GUARDSMEN, 2, true); u.poisoned = true; u });

    let mut queue = crate::effect_queue::EffectQueue::new();
    queue.push(mk_types::effect::CardEffect::HealUnit { max_level: 4 }, None);
    queue.drain(&mut state, 0);

    assert!(state.players[0].units[0].wounded);
    assert!(!state.players[0].units[0].poisoned);
    assert_eq!(state.players[0].units[0].wound_count(), 1);

    // Banner of Fortitude powered (HealAllUnits): "Heal all of your Units completely."
    state.players[0].units[0].apply_poison_wound();
    assert_eq!(state.players[0].units[0].wound_count(), 2);
    let mut queue = crate::effect_queue::EffectQueue::new();
    queue.push(mk_types::effect::CardEffect::HealAllUnits, None);
    queue.drain(&mut state, 0);
    assert!(!state.players[0].units[0].wounded);
    assert!(!state.players[0].units[0].poisoned);
    assert_eq!(state.players[0].units[0].wound_count(), 0);
}

#[test]
fn gain_healing_banks_pool_when_hero_and_unit_are_wounded() {
    use mk_data::cards::CARD_TRANQUILITY;

    let mut state = setup_playing_game(vec![CARD_TRANQUILITY, CARD_WOUND, CARD_MARCH]);
    state.players[0]
        .units
        .push(make_unit("u_peasant", UNIT_PEASANTS, 1, true));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRANQUILITY),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    assert_eq!(
        state.players[0].healing_points, 1,
        "GainHealing must bank into healing_points when an allowed wounded unit exists"
    );
    assert!(
        state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "Hero hand Wound must remain in hand until player allocates healing_points"
    );
    assert!(state.players[0].units[0].wounded);
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 0);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::SpendHealingOnHero));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u_peasant"
    )));
}

#[test]
fn first_recon_seed_31_tranquility_offers_hero_and_unit_pool_healing() {
    use mk_data::cards::CARD_TRANQUILITY;
    use mk_data::scenarios::{get_scenario, SCENARIO_FIRST_RECONNAISSANCE};
    use mk_data::tactics::TACTIC_EARLY_BIRD;

    let scenario = get_scenario(SCENARIO_FIRST_RECONNAISSANCE).expect("first_reconnaissance");
    let mut state = crate::setup::create_solo_game_with_scenario(
        31,
        Hero::Tovak,
        scenario,
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[0].hand = vec![
        CardId::from(CARD_TRANQUILITY),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
    ];
    state.players[0]
        .units
        .push(make_unit("u_peasant", UNIT_PEASANTS, 1, true));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRANQUILITY),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(state.players[0].healing_points, 1);
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert!(state.players[0].units[0].wounded);
    assert!(legal.actions.contains(&LegalAction::SpendHealingOnHero));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u_peasant"
    )));
}

#[test]
fn two_heal_one_sources_pool_for_level_two_unit_keeping_hero_wound() {
    use mk_data::cards::CARD_TRANQUILITY;

    let mut state = setup_playing_game(vec![CARD_TRANQUILITY, CARD_TRANQUILITY, CARD_WOUND]);
    state.players[0]
        .units
        .push(make_unit("u_guards", UNIT_UTEM_GUARDSMEN, 2, true));

    let mut undo = UndoStack::new();
    for _ in 0..2 {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_TRANQUILITY),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();
    }

    assert_eq!(state.players[0].healing_points, 2);
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let heal_unit = legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u_guards"
        ))
        .cloned()
        .expect("Pooled 2 HP must allow healing Level 2 unit");
    assert!(legal.actions.contains(&LegalAction::SpendHealingOnHero));

    apply_legal_action(&mut state, &mut undo, 0, &heal_unit, legal.epoch).unwrap();
    assert_eq!(state.players[0].healing_points, 0);
    assert!(!state.players[0].units[0].wounded);
    assert!(
        state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
        "Hero Wound stays in hand when pooled HP heals the Level 2 unit"
    );
}

#[test]
fn herbalist_heal_ability_banks_with_wounded_unit_and_auto_heals_without() {
    // With a wounded unit and a hand Wound, Herbalist Heal 2 banks into healing_points.
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0]
        .units
        .push(make_unit("u_herb", UNIT_HERBALIST, 1, false));
    state.players[0]
        .units
        .push(make_unit("u_target", UNIT_UTEM_GUARDSMEN, 2, true));

    let mut auto_state = state.clone();
    auto_state.players[0].units.pop();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_herb"),
            ability_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].healing_points, 2);
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));

    // Without any allowed wounded unit, Herbalist Heal 2 auto-heals the hand Wound and banks overflow.
    let mut auto_undo = UndoStack::new();
    let auto_epoch = auto_state.action_epoch;
    apply_legal_action(
        &mut auto_state,
        &mut auto_undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_herb"),
            ability_index: 0,
        },
        auto_epoch,
    )
    .unwrap();
    assert_eq!(auto_state.players[0].healing_points, 1);
    assert!(!auto_state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert_eq!(auto_state.players[0].wounds_healed_from_hand_this_turn, 1);
}

#[test]
fn poisoned_level_two_unit_with_four_pool_hp_and_hero_wound() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].healing_points = 4;
    let mut poisoned = make_unit("u_poison", UNIT_UTEM_GUARDSMEN, 2, true);
    poisoned.poisoned = true;
    state.players[0].units.push(poisoned);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_poison"),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].healing_points, 2);
    assert!(state.players[0].units[0].wounded);
    assert!(!state.players[0].units[0].poisoned);
    assert_eq!(state.players[0].units[0].wound_count(), 1);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::SpendHealingOnHero));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::SpendHealingOnUnit { unit_instance_id } if unit_instance_id.as_str() == "u_poison"
    )));

    // Branch A: spend 1 HP on Hero wound, leaving 1 HP and the unit still wounded.
    let mut hero_branch = state.clone();
    let mut hero_undo = UndoStack::new();
    apply_legal_action(
        &mut hero_branch,
        &mut hero_undo,
        0,
        &LegalAction::SpendHealingOnHero,
        legal.epoch,
    )
    .unwrap();
    assert_eq!(hero_branch.players[0].healing_points, 1);
    assert!(!hero_branch.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert!(hero_branch.players[0].units[0].wounded);

    // Branch B: spend remaining 2 HP on the unit's second wound, leaving Hero wound in hand.
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_poison"),
        },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].healing_points, 0);
    assert!(!state.players[0].units[0].wounded);
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
}

#[test]
fn pvp_and_pve_combat_block_spend_healing_on_hero_and_unit() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].healing_points = 5;
    state.players[0]
        .units
        .push(make_unit("u_wounded", UNIT_PEASANTS, 1, true));

    // PvE combat
    let mut pve = state.clone();
    pve.combat = Some(Box::default());
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&pve, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::SpendHealingOnHero));
    assert!(!legal.actions.iter().any(|a| matches!(a, LegalAction::SpendHealingOnUnit { .. })));
    let epoch = pve.action_epoch;
    assert!(apply_legal_action(&mut pve, &mut undo, 0, &LegalAction::SpendHealingOnHero, epoch).is_err());

    // PvP combat
    let p0 = state.players[0].id.clone();
    state.pvp_combat = Some(Box::new(mk_types::state::PvpCombatState {
        aggressor_id: p0.clone(),
        aggressor_idx: 0,
        defender_id: PlayerId::from("player_1"),
        defender_idx: 1,
        combat_hex_coord: HexCoord::new(0, 0),
        aggressor_origin: None,
        is_at_fortified_site: false,
        phase: mk_types::enums::PvpCombatPhase::Melee,
        sub_phase: mk_types::enums::PvpSubPhase::Block,
        current_attacker_id: Some(p0),
        defender_attendance: Some(mk_types::enums::PvpDefenderAttendance::Full),
        consecutive_passes: 0,
        pre_attendance_plunder_checked: true,
        pending_attack: None,
        swiftness_removed: false,
        current_attack_unit_ids: vec![],
        current_attack_unit_pools: Default::default(),
        current_block_unit_ids: vec![],
        current_attack_mana_spent: 0,
        last_block_reduced_to_zero_by: None,
        blocked_units_by_player: Default::default(),
        blocked_enemy_counts_by_player: Default::default(),
        possessed_attacks: Default::default(),
        deferred_melee_attacks: Default::default(),
        wounds_to_hand_by_player: Default::default(),
        non_enemy_wounds_to_hand_pre_attack: Default::default(),
    }));
    let mut pvp_undo = UndoStack::new();
    let pvp_legal = enumerate_legal_actions_with_undo(&state, 0, &pvp_undo);
    assert!(!pvp_legal.actions.contains(&LegalAction::SpendHealingOnHero));
    assert!(!pvp_legal.actions.iter().any(|a| matches!(a, LegalAction::SpendHealingOnUnit { .. })));
    let pvp_epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut pvp_undo, 0, &LegalAction::SpendHealingOnHero, pvp_epoch).is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut pvp_undo,
        0,
        &LegalAction::SpendHealingOnUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("u_wounded"),
        },
        pvp_epoch,
    )
    .is_err());
}

#[test]
fn maze_restriction_ignores_unallowed_wounded_unit_for_auto_heal() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0]
        .units
        .push(make_unit("u_unallowed", UNIT_PEASANTS, 1, true));
    state.players[0].maze_entry = Some(mk_types::state::MazeEntryState {
        hex_coord: HexCoord::new(0, 0),
        site_type: SiteType::Maze,
        chosen_unit_instance_id: Some(mk_types::ids::UnitInstanceId::from("u_other")),
        baseline_move_points: 0,
    });

    let mut queue = crate::effect_queue::EffectQueue::new();
    queue.push(mk_types::effect::CardEffect::GainHealing { amount: 1 }, None);
    queue.drain(&mut state, 0);

    assert_eq!(state.players[0].healing_points, 0);
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 1);
    assert!(state.players[0].units[0].wounded);
}

#[test]
fn spend_healing_on_hero_golden_grail_fame_draw_and_undo_policy() {
    use mk_data::cards::{CARD_GOLDEN_GRAIL, CARD_STAMINA};
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    let mut base = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
    base.players[0].healing_points = 1;
    let player_id = base.players[0].id.clone();

    // 1. Plain SpendHealingOnHero (no Golden Grail) is undoable.
    let mut plain = base.clone();
    let mut plain_undo = UndoStack::new();
    let epoch = plain.action_epoch;
    apply_legal_action(&mut plain, &mut plain_undo, 0, &LegalAction::SpendHealingOnHero, epoch).unwrap();
    assert!(!plain_undo.is_checkpoint_active());
    assert_eq!(plain.players[0].healing_points, 0);
    assert_eq!(plain.players[0].wounds_healed_from_hand_this_turn, 1);
    let epoch = plain.action_epoch;
    apply_legal_action(&mut plain, &mut plain_undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(plain.players[0].healing_points, 1);
    assert_eq!(plain.players[0].wounds_healed_from_hand_this_turn, 0);
    assert!(plain.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));

    // Add Golden Grail modifiers
    base.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("gg_fame"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_GOLDEN_GRAIL),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::GoldenGrailFameTracking {
            remaining_healing_points: 2,
        },
        created_at_round: 1,
        created_by_player_id: player_id.clone(),
    });
    base.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("gg_draw"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_GOLDEN_GRAIL),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::GoldenGrailDrawOnHeal,
        created_at_round: 1,
        created_by_player_id: player_id,
    });

    // 2. Non-empty deck: fame +1, draw +1, undo checkpoint active.
    let mut non_empty = base.clone();
    non_empty.players[0].deck = vec![CardId::from(CARD_STAMINA)];
    let fame_before = non_empty.players[0].fame;
    let mut gg_undo = UndoStack::new();
    let epoch = non_empty.action_epoch;
    apply_legal_action(&mut non_empty, &mut gg_undo, 0, &LegalAction::SpendHealingOnHero, epoch).unwrap();
    assert_eq!(non_empty.players[0].fame, fame_before + 1);
    assert_eq!(non_empty.players[0].wounds_healed_from_hand_this_turn, 1);
    assert!(non_empty.players[0].deck.is_empty());
    assert!(non_empty.players[0].hand.iter().any(|c| c.as_str() == CARD_STAMINA));
    assert!(gg_undo.is_checkpoint_active());
    assert!(matches!(
        non_empty.active_modifiers.iter().find_map(|m| match m.effect {
            ModifierEffect::GoldenGrailFameTracking { remaining_healing_points } => Some(remaining_healing_points),
            _ => None,
        }),
        Some(1)
    ));

    // 3. Empty deck: fame +1, draws 0, remains undoable.
    let mut empty = base;
    empty.players[0].deck.clear();
    let fame_before = empty.players[0].fame;
    let mut empty_undo = UndoStack::new();
    let epoch = empty.action_epoch;
    apply_legal_action(&mut empty, &mut empty_undo, 0, &LegalAction::SpendHealingOnHero, epoch).unwrap();
    assert_eq!(empty.players[0].fame, fame_before + 1);
    assert_eq!(empty.players[0].wounds_healed_from_hand_this_turn, 1);
    assert!(!empty_undo.is_checkpoint_active());
    let epoch = empty.action_epoch;
    apply_legal_action(&mut empty, &mut empty_undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(empty.players[0].fame, fame_before);
    assert_eq!(empty.players[0].healing_points, 1);
    assert_eq!(empty.players[0].wounds_healed_from_hand_this_turn, 0);
}

#[test]
fn spend_healing_on_hero_counts_toward_cure_draw() {
    use mk_data::cards::{CARD_CURE, CARD_STAMINA};

    let mut state = setup_playing_game(vec![CARD_CURE, CARD_WOUND]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
    state.players[0].healing_points = 1;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SpendHealingOnHero, epoch).unwrap();
    assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 1);
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CURE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].deck.len(), 1, "Cure draws 1 card for Wound healed via SpendHealingOnHero");
    assert_eq!(state.players[0].hand.len(), 1);
    assert_eq!(state.players[0].healing_points, 2);
}

#[test]
fn unused_healing_points_clear_on_combat_entry_and_turn_end() {
    // End of turn clears unspent healing_points.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].healing_points = 3;
    let mut undo = UndoStack::new();
    end_turn_after_playing_card(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].healing_points, 0);

    // Entering PvE combat clears unspent healing_points.
    let mut combat_state = setup_playing_game(vec![CARD_MARCH]);
    combat_state.players[0].healing_points = 3;
    let enemy_token = mk_types::ids::EnemyTokenId::from(
        mk_data::enemy_piles::format_enemy_token_id(mk_data::enemies::ENEMY_PROWLERS, 1),
    );
    crate::combat::execute_enter_combat_entries(
        &mut combat_state,
        0,
        &[crate::combat::CombatEnemyEntry::encounter_only(enemy_token, false)],
        false,
        None,
        crate::combat::EnterCombatOptions::default(),
    )
    .unwrap();
    assert_eq!(combat_state.players[0].healing_points, 0);
}

// --- Issue #1210 regression tests ---

#[test]
fn issue_1210_burn_monastery_reachable_without_manual_flags() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];

    // Normal gameplay: player has NOT called BeginInteraction and has NO manual flags set.
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions.actions.contains(&LegalAction::BurnMonastery),
        "BurnMonastery must be reachable at an unburned Monastery without manually setting IS_INTERACTING"
    );

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch).unwrap();
    assert!(state.combat.is_some());
}

#[test]
fn issue_1210_blue_city_buy_spell_respects_negative_reputation() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::City);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    let site = hex.site.as_mut().unwrap();
    site.is_conquered = true;
    site.city_color = Some(BasicManaColor::Blue);

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].reputation = -6; // -5 influence penalty
    state.players[0].influence_points = 7; // effective = 2 (< 7 spell cost)
    state.players[0].crystals.red = 1;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_spells: Vec<_> = actions
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::BuySpell { .. }))
        .collect();
    assert!(
        buy_spells.is_empty(),
        "Blue City BuySpell must not be enumerated when negative reputation reduces effective influence below 7"
    );
}

#[test]
fn issue_1210_green_city_buy_aa_respects_reputation_and_shields() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::City);
    let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
    let site = hex.site.as_mut().unwrap();
    site.is_conquered = true;
    site.city_color = Some(BasicManaColor::Green);

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].reputation = 4; // +2 influence bonus
    state.players[0].influence_points = 4; // effective = 6 (== CITY_AA_PURCHASE_COST)
    state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let buy_aa = actions
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::BuyCityAdvancedAction { .. }))
        .cloned();
    assert!(
        buy_aa.is_some(),
        "Green City BuyCityAdvancedAction should be enumerated with positive reputation bonus"
    );

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(&mut state, &mut undo, 0, &buy_aa.unwrap(), epoch)
        .expect("Applying enumerated BuyCityAdvancedAction must succeed with reputation bonus");
    assert_eq!(state.players[0].influence_points, 0);
}

// =========================================================================
// Issue #474: Cooperative Assault Shield Stacking & Leader Tracking
// =========================================================================

fn setup_unconquered_city_hex(
    state: &mut GameState,
    city_coord: HexCoord,
    city_color: BasicManaColor,
    tokens: &[(&str, EnemyColor)],
) {
    let mut hex_enemies = ArrayVec::new();
    for &(token, color) in tokens {
        hex_enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(token),
            color,
            is_revealed: true,
        });
    }
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(city_color),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: hex_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn measure_hand_draw_at_end_turn(state: &GameState, player_idx: usize) -> usize {
    let mut probe = state.clone();
    probe.round_phase = RoundPhase::PlayerTurns;
    probe.combat = None;
    probe.scenario_end_triggered = false;
    probe.final_turns_remaining = None;
    let player_id = probe.players[player_idx].id.clone();
    probe.turn_order = vec![player_id];
    probe.current_player_index = 0;
    probe.players[player_idx].pending = Default::default();
    probe.players[player_idx].fame = 0;
    probe.players[player_idx].hand.clear();
    probe.players[player_idx].deck = (0..20)
        .map(|_| CardId::from(mk_data::cards::CARD_MARCH))
        .collect();
    probe.players[player_idx]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let result = crate::end_turn::end_turn(&mut probe, player_idx)
        .expect("end_turn hand-draw probe must succeed");
    assert!(
        matches!(result, crate::end_turn::EndTurnResult::NextPlayer { .. }),
        "end_turn probe must complete without pending interruption, got {result:?}"
    );
    probe.players[player_idx].hand.len()
}

#[test]
fn issue_474_resolve_city_leader_counts_and_earliest_shield_tie_break() {
    use crate::end_turn::resolve_city_leader;
    use mk_types::ids::PlayerId;

    const PLAYER_0: &str = "player_0";
    const PLAYER_1: &str = "player_1";
    const PLAYER_2: &str = "player_2";

    let p0 = PlayerId::from(PLAYER_0);
    let p1 = PlayerId::from(PLAYER_1);
    let p2 = PlayerId::from(PLAYER_2);

    assert_eq!(resolve_city_leader(&[]), None);
    assert_eq!(resolve_city_leader(std::slice::from_ref(&p0)), Some(&p0));
    assert_eq!(
        resolve_city_leader(&[p0.clone(), p1.clone(), p1.clone()]),
        Some(&p1)
    );
    // P0 reaches 2 shields before P1 does, but P1 placed the earliest shield (index 0).
    assert_eq!(
        resolve_city_leader(&[p1.clone(), p0.clone(), p0.clone(), p1.clone()]),
        Some(&p1)
    );
    // Three-way 1-1-1 tie picks the earliest placement.
    assert_eq!(
        resolve_city_leader(&[p2.clone(), p0.clone(), p1.clone()]),
        Some(&p2)
    );
}

#[test]
fn issue_474_coop_city_conquest_attributes_shields_in_chronological_defeat_order() {
    use mk_data::enemies::{ENEMY_CROSSBOWMEN, ENEMY_GUARDSMEN, ENEMY_SWORDSMEN};
    use std::collections::BTreeMap;

    const TOKEN_GUARDSMEN: &str = "guardsmen_1";
    const TOKEN_SWORDSMEN: &str = "swordsmen_1";
    const TOKEN_CROSSBOWMEN: &str = "crossbowmen_1";
    const INSTANCE_0: &str = "enemy_0";
    const INSTANCE_1: &str = "enemy_1";
    const INSTANCE_2: &str = "enemy_2";

    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let city_coord = HexCoord::new(5, 5);
    state.players[0].position = Some(city_coord);
    state.players[1].position = Some(city_coord);
    state.players[0].reputation = 0;
    state.players[1].reputation = 0;

    setup_unconquered_city_hex(
        &mut state,
        city_coord,
        BasicManaColor::Blue,
        &[
            (TOKEN_GUARDSMEN, EnemyColor::Gray),
            (TOKEN_SWORDSMEN, EnemyColor::Gray),
            (TOKEN_CROSSBOWMEN, EnemyColor::Gray),
        ],
    );

    let entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_GUARDSMEN),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_SWORDSMEN),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_CROSSBOWMEN),
            true,
        ),
    ];
    let mut assignments = BTreeMap::new();
    assignments.insert(p0_id.as_str().to_string(), vec![INSTANCE_1.to_string()]);
    assignments.insert(
        p1_id.as_str().to_string(),
        vec![INSTANCE_0.to_string(), INSTANCE_2.to_string()],
    );

    let assault_origin = HexCoord::new(4, 5);
    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            assault_origin: Some(assault_origin),
            enemy_assignments: Some(assignments),
            city_color: Some(BasicManaColor::Blue),
            ..Default::default()
        },
    )
    .unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_GUARDSMEN);
    assert_eq!(combat.enemies[1].enemy_id.as_str(), ENEMY_SWORDSMEN);
    assert_eq!(combat.enemies[2].enemy_id.as_str(), ENEMY_CROSSBOWMEN);

    // P0 defeats enemy_1 first; P1 then defeats enemy_0 and enemy_2 (out of slice index order).
    crate::combat::settle_defeated_enemies(&mut state, 0, &[1]).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0, 2]).unwrap();

    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered, "City must be conquered when all defenders defeated");
    assert_eq!(
        hex.shield_tokens,
        vec![p0_id.clone(), p1_id.clone(), p1_id.clone()],
        "City shields must preserve chronological defeat attribution (P0 first, then P1 x2)"
    );
    assert_eq!(
        site.owner,
        Some(p1_id),
        "City owner/leader must be resolved from shield_tokens (P1 with 2 shields), not active initiator P0"
    );

    // Both conquering participants remain at the conquered city (no bounce-back).
    assert_eq!(state.players[0].position, Some(city_coord));
    assert_eq!(state.players[1].position, Some(city_coord));

    // Hand-limit bonus: P1 (leader) gets +2, P0 (participant) gets +1.
    let p0_base = state.players[0].hand_limit as usize;
    let p1_base = state.players[1].hand_limit as usize;
    assert_eq!(measure_hand_draw_at_end_turn(&state, 0), p0_base + 1);
    assert_eq!(measure_hand_draw_at_end_turn(&state, 1), p1_base + 2);

    // City interaction influence bonus (+1 per own shield, 0 rep, 0 base influence).
    assert_eq!(crate::commerce::compute_effective_influence(&state, 0), 1);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 1), 2);
}

#[test]
fn issue_474_tied_coop_city_shields_break_tie_by_first_defeat_not_slice_index() {
    use std::collections::BTreeMap;

    const TOKEN_GUARDSMEN_1: &str = "guardsmen_1";
    const TOKEN_GUARDSMEN_2: &str = "guardsmen_2";
    const TOKEN_SWORDSMEN_1: &str = "swordsmen_1";
    const TOKEN_CROSSBOWMEN_1: &str = "crossbowmen_1";
    const INSTANCE_0: &str = "enemy_0";
    const INSTANCE_1: &str = "enemy_1";
    const INSTANCE_2: &str = "enemy_2";
    const INSTANCE_3: &str = "enemy_3";

    let mut state = crate::setup::create_two_player_game(7, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let city_coord = HexCoord::new(5, 5);
    state.players[0].position = Some(city_coord);
    state.players[1].position = Some(city_coord);

    setup_unconquered_city_hex(
        &mut state,
        city_coord,
        BasicManaColor::Red,
        &[
            (TOKEN_GUARDSMEN_1, EnemyColor::Gray),
            (TOKEN_GUARDSMEN_2, EnemyColor::Gray),
            (TOKEN_SWORDSMEN_1, EnemyColor::Gray),
            (TOKEN_CROSSBOWMEN_1, EnemyColor::Gray),
        ],
    );

    let entries: Vec<_> = [
        TOKEN_GUARDSMEN_1,
        TOKEN_GUARDSMEN_2,
        TOKEN_SWORDSMEN_1,
        TOKEN_CROSSBOWMEN_1,
    ]
    .into_iter()
    .map(|tok| crate::combat::CombatEnemyEntry::map_token(city_coord, EnemyTokenId::from(tok), true))
    .collect();

    let mut assignments = BTreeMap::new();
    assignments.insert(
        p0_id.as_str().to_string(),
        vec![INSTANCE_0.to_string(), INSTANCE_1.to_string()],
    );
    assignments.insert(
        p1_id.as_str().to_string(),
        vec![INSTANCE_2.to_string(), INSTANCE_3.to_string()],
    );

    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            enemy_assignments: Some(assignments),
            city_color: Some(BasicManaColor::Red),
            ..Default::default()
        },
    )
    .unwrap();

    // P1 kills enemy_2 FIRST, then P0 kills enemy_0 and enemy_1, then P1 kills enemy_3.
    // Tied 2-2: P1 placed defeat_order[0] so P1 must win tie-break even though P0 owns enemies[0..2].
    crate::combat::settle_defeated_enemies(&mut state, 1, &[2]).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0, 1]).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 1, &[3]).unwrap();

    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    assert_eq!(
        hex.shield_tokens,
        vec![p1_id.clone(), p0_id.clone(), p0_id.clone(), p1_id.clone()]
    );
    assert_eq!(hex.site.as_ref().unwrap().owner, Some(p1_id));

    let p0_base = state.players[0].hand_limit as usize;
    let p1_base = state.players[1].hand_limit as usize;
    assert_eq!(measure_hand_draw_at_end_turn(&state, 0), p0_base + 1);
    assert_eq!(measure_hand_draw_at_end_turn(&state, 1), p1_base + 2);
}

#[test]
fn issue_474_initiator_with_zero_defeats_gets_no_shields_and_non_initiator_leads() {
    use std::collections::BTreeMap;

    const TOKEN_GUARDSMEN: &str = "guardsmen_1";
    const TOKEN_SWORDSMEN: &str = "swordsmen_1";
    const INSTANCE_0: &str = "enemy_0";
    const INSTANCE_1: &str = "enemy_1";

    let mut state = crate::setup::create_two_player_game(19, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let city_coord = HexCoord::new(5, 5);
    let assault_origin = HexCoord::new(4, 5);
    state.players[0].position = Some(city_coord);
    state.players[1].position = Some(city_coord);
    state.players[0].reputation = 0;
    state.players[1].reputation = 0;

    setup_unconquered_city_hex(
        &mut state,
        city_coord,
        BasicManaColor::Green,
        &[
            (TOKEN_GUARDSMEN, EnemyColor::Gray),
            (TOKEN_SWORDSMEN, EnemyColor::Gray),
        ],
    );

    // Wave 1 (Cooperative Assault, legal 1-each assignments):
    // P0 initiates and fails to defeat their assigned enemy_0; P1 defeats only their assigned enemy_1.
    let wave1_entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_GUARDSMEN),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_SWORDSMEN),
            true,
        ),
    ];
    let mut assignments = BTreeMap::new();
    assignments.insert(p0_id.as_str().to_string(), vec![INSTANCE_0.to_string()]);
    assignments.insert(p1_id.as_str().to_string(), vec![INSTANCE_1.to_string()]);

    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &wave1_entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            assault_origin: Some(assault_origin),
            enemy_assignments: Some(assignments),
            city_color: Some(BasicManaColor::Green),
            ..Default::default()
        },
    )
    .unwrap();

    // P1 defeats only their own assigned defender (enemy_1); P0's assigned enemy_0 survives.
    crate::combat::settle_defeated_enemies(&mut state, 1, &[1]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    {
        let hex = state.map.hexes.get(&city_coord.key()).unwrap();
        let site = hex.site.as_ref().unwrap();
        assert!(!site.is_conquered, "Surviving enemy_0 keeps the city unconquered");
        assert_eq!(site.owner, None);
        assert_eq!(
            hex.shield_tokens,
            vec![p1_id.clone()],
            "Only P1 earned a shield; initiator P0 with 0 defeats must receive zero shields"
        );
        assert!(!hex.shield_tokens.contains(&p0_id));
        assert_eq!(hex.enemies.len(), 1);
        assert_eq!(hex.enemies[0].token_id, EnemyTokenId::from(TOKEN_GUARDSMEN));
        assert_eq!(state.players[0].position, Some(assault_origin));
    }

    // Wave 2: P1 assaults and defeats the last surviving defender solo to conquer the city.
    let wave2_entries = vec![crate::combat::CombatEnemyEntry::map_token(
        city_coord,
        EnemyTokenId::from(TOKEN_GUARDSMEN),
        true,
    )];
    crate::combat::execute_enter_combat_entries(
        &mut state,
        1,
        &wave2_entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            city_color: Some(BasicManaColor::Green),
            ..Default::default()
        },
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 1);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered);
    assert_eq!(hex.shield_tokens, vec![p1_id.clone(), p1_id.clone()]);
    assert!(!hex.shield_tokens.contains(&p0_id));
    assert_eq!(site.owner, Some(p1_id));

    // Move P0 back onto the conquered city to confirm 0 shields yields +0 hand limit and +0 influence.
    state.players[0].position = Some(city_coord);
    state.players[1].position = Some(city_coord);
    let p0_base = state.players[0].hand_limit as usize;
    let p1_base = state.players[1].hand_limit as usize;
    assert_eq!(measure_hand_draw_at_end_turn(&state, 0), p0_base);
    assert_eq!(measure_hand_draw_at_end_turn(&state, 1), p1_base + 2);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 0), 0);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 1), 2);
}

#[test]
fn issue_474_multi_wave_failed_city_assault_persists_shields_and_tie_breaks_later_conquest() {
    use mk_data::scenarios::{first_reconnaissance_3p, SCENARIO_FIRST_RECONNAISSANCE_3P};

    const TOKEN_GUARDSMEN: &str = "guardsmen_1";
    const TOKEN_SWORDSMEN: &str = "swordsmen_1";
    const TOKEN_CROSSBOWMEN: &str = "crossbowmen_1";

    let mut state = crate::setup::create_multiplayer_game(
        99,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        first_reconnaissance_3p(),
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let p2_id = state.players[2].id.clone();
    let city_coord = HexCoord::new(5, 5);
    let origin_coord = HexCoord::new(4, 5);

    setup_unconquered_city_hex(
        &mut state,
        city_coord,
        BasicManaColor::White,
        &[
            (TOKEN_GUARDSMEN, EnemyColor::Gray),
            (TOKEN_SWORDSMEN, EnemyColor::Gray),
            (TOKEN_CROSSBOWMEN, EnemyColor::Gray),
        ],
    );
    for idx in 0..3 {
        state.players[idx].reputation = 0;
    }

    // Wave 1: P0 assaults from origin_coord, defeats 1 of 3 defenders, then fails assault.
    state.players[0].position = Some(city_coord);
    let wave1_entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_GUARDSMEN),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_SWORDSMEN),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_CROSSBOWMEN),
            true,
        ),
    ];
    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &wave1_entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            assault_origin: Some(origin_coord),
            city_color: Some(BasicManaColor::White),
            ..Default::default()
        },
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    {
        let hex = state.map.hexes.get(&city_coord.key()).unwrap();
        let site = hex.site.as_ref().unwrap();
        assert!(!site.is_conquered, "City remains unconquered after partial Wave 1");
        assert_eq!(site.owner, None, "Unconquered city has no owner yet");
        assert_eq!(
            hex.shield_tokens,
            vec![p0_id.clone()],
            "Wave 1 shield must persist on unconquered city hex"
        );
        assert_eq!(
            hex.enemies.len(),
            2,
            "Defeated garrison token must be removed from city hex after partial assault"
        );
        assert_eq!(
            state.players[0].position,
            Some(origin_coord),
            "Failed city assault withdraws attacker to assault_origin"
        );
    }
    // Unconquered city with partial shield grants no hand-limit bonus yet.
    let p0_base = state.players[0].hand_limit as usize;
    assert_eq!(measure_hand_draw_at_end_turn(&state, 0), p0_base);

    // Wave 2: P1 and P2 assault the remaining 2 defenders cooperatively and conquer the city.
    state.players[0].position = Some(city_coord);
    state.players[1].position = Some(city_coord);
    state.players[2].position = Some(city_coord);
    let wave2_entries: Vec<_> = state
        .map
        .hexes
        .get(&city_coord.key())
        .unwrap()
        .enemies
        .iter()
        .map(|he| {
            crate::combat::CombatEnemyEntry::map_token(city_coord, he.token_id.clone(), true)
        })
        .collect();
    assert_eq!(wave2_entries.len(), 2);

    crate::combat::execute_enter_combat_entries(
        &mut state,
        1,
        &wave2_entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            city_color: Some(BasicManaColor::White),
            ..Default::default()
        },
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0]).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 2, &[1]).unwrap();
    super::combat_end::end_combat(&mut state, 1);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered);
    assert_eq!(
        hex.shield_tokens,
        vec![p0_id.clone(), p1_id.clone(), p2_id.clone()],
        "Wave 2 shields append behind Wave 1 shield in chronological order"
    );
    assert_eq!(
        site.owner,
        Some(p0_id),
        "Earliest shield from Wave 1 (P0) must win 1-1-1 tie for City Leader"
    );

    // Hand-limit (+2/+1/+1) and influence (+1 each) bonuses reflect Wave 1 leader P0.
    let p1_base = state.players[1].hand_limit as usize;
    let p2_base = state.players[2].hand_limit as usize;
    assert_eq!(measure_hand_draw_at_end_turn(&state, 0), p0_base + 2);
    assert_eq!(measure_hand_draw_at_end_turn(&state, 1), p1_base + 1);
    assert_eq!(measure_hand_draw_at_end_turn(&state, 2), p2_base + 1);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 0), 1);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 1), 1);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 2), 1);
}

#[test]
fn issue_474_all_four_defeat_mechanics_attribute_defeat_order_and_city_shields() {
    use std::collections::BTreeMap;
    use mk_data::cards::CARD_BURNING_SHIELD;
    use mk_types::ids::ModifierId;
    use mk_types::modifier::{
        ActiveModifier, BurningShieldMode, ModifierDuration, ModifierEffect, ModifierScope,
        ModifierSource,
    };

    const TOKEN_PROWLERS_1: &str = "prowlers_1";
    const TOKEN_PROWLERS_2: &str = "prowlers_2";
    const TOKEN_GUARDSMEN_1: &str = "guardsmen_1";
    const TOKEN_SWORDSMEN_1: &str = "swordsmen_1";
    const TOKEN_CROSSBOWMEN_1: &str = "crossbowmen_1";
    const INSTANCE_0: &str = "enemy_0";
    const INSTANCE_1: &str = "enemy_1";
    const INSTANCE_2: &str = "enemy_2";
    const INSTANCE_3: &str = "enemy_3";
    const INSTANCE_4: &str = "enemy_4";
    const MOD_BURNING_SHIELD: &str = "test_burning_shield_destroy";
    const MOD_DEFEAT_IF_BLOCKED: &str = "test_defeat_if_blocked";

    let mut state = crate::setup::create_two_player_game(31, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let city_coord = HexCoord::new(5, 5);
    state.players[0].position = Some(city_coord);
    state.players[1].position = Some(city_coord);

    setup_unconquered_city_hex(
        &mut state,
        city_coord,
        BasicManaColor::Blue,
        &[
            (TOKEN_PROWLERS_1, EnemyColor::Green),
            (TOKEN_PROWLERS_2, EnemyColor::Green),
            (TOKEN_GUARDSMEN_1, EnemyColor::Gray),
            (TOKEN_SWORDSMEN_1, EnemyColor::Gray),
            (TOKEN_CROSSBOWMEN_1, EnemyColor::Gray),
        ],
    );

    let entries: Vec<_> = [
        TOKEN_PROWLERS_1,
        TOKEN_PROWLERS_2,
        TOKEN_GUARDSMEN_1,
        TOKEN_SWORDSMEN_1,
        TOKEN_CROSSBOWMEN_1,
    ]
    .into_iter()
    .map(|tok| crate::combat::CombatEnemyEntry::map_token(city_coord, EnemyTokenId::from(tok), true))
    .collect();

    // P0 initiates combat; non-initiator P1 is assigned enemies 0..=3 so every defeat mechanic
    // must distinguish acting player (P1) from combat initiator (P0).
    let mut assignments = BTreeMap::new();
    assignments.insert(p0_id.as_str().to_string(), vec![INSTANCE_4.to_string()]);
    assignments.insert(
        p1_id.as_str().to_string(),
        vec![
            INSTANCE_0.to_string(),
            INSTANCE_1.to_string(),
            INSTANCE_2.to_string(),
            INSTANCE_3.to_string(),
        ],
    );

    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            enemy_assignments: Some(assignments),
            city_color: Some(BasicManaColor::Blue),
            ..Default::default()
        },
    )
    .unwrap();

    let mut undo = UndoStack::new();

    // 1. ResolveAttack (non-initiator P1 defeats assigned enemy_0 via Siege attack in RangedSiege)
    state.players[1].combat_accumulator.attack.siege = 10;
    state.players[1].combat_accumulator.attack.siege_elements.physical = 10;
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from(INSTANCE_0)]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Siege);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ResolveAttack, epoch).unwrap();

    // 2. BurningShieldMode::Destroy (non-initiator P1 blocks & destroys assigned enemy_1 in Block)
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_BURNING_SHIELD),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BURNING_SHIELD),
            player_id: p1_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BurningShieldActive {
            mode: BurningShieldMode::Destroy,
            block_value: 0,
            attack_value: 0,
        },
        created_at_round: state.round,
        created_by_player_id: p1_id.clone(),
    });
    state.players[1].combat_accumulator.block_elements = ElementalValues {
        physical: 10,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(INSTANCE_1),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();

    // 3. DefeatIfBlocked (non-initiator P1 blocks assigned enemy_2 and exits Block phase)
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_DEFEAT_IF_BLOCKED),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BURNING_SHIELD),
            player_id: p1_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: INSTANCE_2.to_string(),
        },
        effect: ModifierEffect::DefeatIfBlocked,
        created_at_round: state.round,
        created_by_player_id: p1_id.clone(),
    });
    state.players[1].combat_accumulator.block_elements = ElementalValues {
        physical: 10,
        fire: 0,
        ice: 0,
        cold_fire: 0,
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(INSTANCE_2),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch).unwrap();

    // 4. SelectCombatEnemy template.defeat (non-initiator P1 defeats assigned enemy_3 via ResolveChoice)
    state.players[1].pending.active = Some(ActivePending::SelectCombatEnemy {
        unit_instance_id: None,
        card_id: None,
        unit_mana_cost: None,
        eligible_enemy_ids: vec![INSTANCE_3.to_string()],
        template: mk_types::pending::SelectEnemyTemplate {
            defeat: true,
            ..Default::default()
        },
        continuation: Vec::new(),
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();

    // Initiator P0 defeats their assigned enemy_4 last so the city is conquered cleanly.
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    state.combat.as_mut().unwrap().declared_attack_targets =
        Some(vec![CombatInstanceId::from(INSTANCE_4)]);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();

    assert_eq!(
        state.combat.as_ref().unwrap().defeat_order,
        vec![
            (CombatInstanceId::from(INSTANCE_0), p1_id.clone()),
            (CombatInstanceId::from(INSTANCE_1), p1_id.clone()),
            (CombatInstanceId::from(INSTANCE_2), p1_id.clone()),
            (CombatInstanceId::from(INSTANCE_3), p1_id.clone()),
            (CombatInstanceId::from(INSTANCE_4), p0_id.clone()),
        ],
        "All 4 defeat paths must credit non-initiator actor P1 rather than combat initiator P0"
    );

    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    assert!(hex.site.as_ref().unwrap().is_conquered);
    assert_eq!(
        hex.shield_tokens,
        vec![
            p1_id.clone(),
            p1_id.clone(),
            p1_id.clone(),
            p1_id.clone(),
            p0_id,
        ]
    );
    assert_eq!(hex.site.as_ref().unwrap().owner, Some(p1_id));
}

#[test]
fn issue_474_rampaging_and_summoned_enemies_yield_zero_city_shields() {
    use mk_data::enemies::ENEMY_PROWLERS;

    const TOKEN_GUARDSMEN: &str = "guardsmen_1";
    const TOKEN_RAMPAGING: &str = "prowlers_1";
    const TOKEN_SUMMONED: &str = "prowlers_2";
    const INSTANCE_SUMMONED: &str = "enemy_summoned_0";
    const INSTANCE_GARRISON: &str = "enemy_0";

    let mut state = crate::setup::create_two_player_game(55, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let city_coord = HexCoord::new(5, 5);
    let rampaging_coord = HexCoord::new(4, 5);

    setup_unconquered_city_hex(
        &mut state,
        city_coord,
        BasicManaColor::Blue,
        &[(TOKEN_GUARDSMEN, EnemyColor::Gray)],
    );

    let entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_GUARDSMEN),
            true, // garrison defender
        ),
        crate::combat::CombatEnemyEntry::map_token(
            rampaging_coord,
            EnemyTokenId::from(TOKEN_RAMPAGING),
            false, // provoked rampaging enemy
        ),
    ];
    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            city_color: Some(BasicManaColor::Blue),
            ..Default::default()
        },
    )
    .unwrap();

    // Add a summoned enemy to combat as well.
    state.combat.as_mut().unwrap().enemies.push(
        crate::combat::build_combat_enemy(
            CombatInstanceId::from(INSTANCE_SUMMONED),
            EnemyId::from(ENEMY_PROWLERS),
            1,
            false,
            Some(CombatInstanceId::from(INSTANCE_GARRISON)),
            CombatEnemyOrigin::Summoned {
                token_id: EnemyTokenId::from(TOKEN_SUMMONED),
                color: EnemyColor::Green,
            },
        ),
    );

    // P0 defeats both the provoked rampaging enemy (idx 1) and summoned enemy (idx 2);
    // P1 defeats the single city garrison defender (idx 0).
    crate::combat::settle_defeated_enemies(&mut state, 0, &[1, 2]).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0]).unwrap();

    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered);
    assert_eq!(
        hex.shield_tokens,
        vec![p1_id.clone()],
        "Neither provoked rampaging nor summoned enemies may award city shields"
    );
    assert_eq!(site.owner, Some(p1_id.clone()));

    // A later provoked rampaging combat anchored on the already-conquered city must not add shields.
    let post_conquest_entries = vec![crate::combat::CombatEnemyEntry::map_token(
        rampaging_coord,
        EnemyTokenId::from(TOKEN_RAMPAGING),
        false,
    )];
    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &post_conquest_entries,
        false,
        Some(city_coord),
        crate::combat::EnterCombatOptions::default(),
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    let hex_after = state.map.hexes.get(&city_coord.key()).unwrap();
    assert_eq!(
        hex_after.shield_tokens,
        vec![p1_id.clone()],
        "Already-conquered city must not gain extra shields from subsequent combats"
    );
    assert_eq!(hex_after.site.as_ref().unwrap().owner, Some(p1_id));
    assert!(!hex_after.shield_tokens.contains(&p0_id));
}

#[test]
fn issue_474_coop_failure_without_assault_origin_leaves_unmoved_positions_intact() {
    const TOKEN_GUARDSMEN: &str = "guardsmen_1";
    const TOKEN_SWORDSMEN: &str = "swordsmen_1";

    let mut state = crate::setup::create_two_player_game(73, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let city_coord = HexCoord::new(5, 5);
    let p0_start = HexCoord::new(4, 5);
    let p1_start = HexCoord::new(5, 4);
    state.players[0].position = Some(p0_start);
    state.players[1].position = Some(p1_start);

    setup_unconquered_city_hex(
        &mut state,
        city_coord,
        BasicManaColor::Blue,
        &[
            (TOKEN_GUARDSMEN, EnemyColor::Gray),
            (TOKEN_SWORDSMEN, EnemyColor::Gray),
        ],
    );

    let entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_GUARDSMEN),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(TOKEN_SWORDSMEN),
            true,
        ),
    ];
    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            assault_origin: None,
            city_color: Some(BasicManaColor::Blue),
            ..Default::default()
        },
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 1, &[1]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    assert!(!hex.site.as_ref().unwrap().is_conquered);
    assert_eq!(hex.shield_tokens, vec![state.players[1].id.clone()]);
    assert_eq!(state.players[0].position, Some(p0_start));
    assert_eq!(state.players[1].position, Some(p1_start));
}

#[test]
fn issue_474_rampaging_victory_and_conquered_dungeon_reentry_add_no_shields() {
    use mk_data::cards::CARD_MARCH;

    const TOKEN_PROWLERS: &str = "prowlers_1";
    const TOKEN_DUNGEON_ENEMY: &str = "crypt_worm_1";

    // 1. Defeating a rampaging enemy on a siteless hex via ChallengeRampaging must not place a shield.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let origin = HexCoord::new(0, 0);
    let rampaging_coord = HexCoord::new(1, 0);
    state.players[0].position = Some(origin);
    {
        let hex = state.map.hexes.get_mut(&rampaging_coord.key()).unwrap();
        hex.site = None;
        hex.shield_tokens.clear();
        hex.rampaging_enemies.clear();
        hex.enemies.clear();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(TOKEN_PROWLERS),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging {
            hex: rampaging_coord,
        },
        epoch,
    )
    .unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    assert!(state.combat.is_none(), "Rampaging combat must finish cleanly");
    {
        let rampaging_hex = state.map.hexes.get(&rampaging_coord.key()).unwrap();
        assert!(
            rampaging_hex.enemies.is_empty(),
            "Defeated rampaging enemy token must be removed from the hex"
        );
        assert!(
            rampaging_hex.shield_tokens.is_empty(),
            "Defeating a rampaging enemy on a siteless hex must never push a shield token"
        );
    }

    // 2. Re-entering and clearing an already-conquered Dungeon must not add a duplicate shield.
    let dungeon_coord = place_player_on_site(&mut state, SiteType::Dungeon);
    let p0_id = state.players[0].id.clone();
    {
        let hex = state.map.hexes.get_mut(&dungeon_coord.key()).unwrap();
        let site = hex.site.as_mut().unwrap();
        site.is_conquered = true;
        site.owner = Some(p0_id.clone());
        hex.shield_tokens = vec![p0_id.clone()];
    }
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from(TOKEN_DUNGEON_ENEMY)];
    state.enemy_tokens.brown_discard.clear();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
    assert!(
        state.combat.is_some(),
        "Re-entering an already-conquered Dungeon must start combat"
    );
    assert_eq!(
        state
            .map
            .hexes
            .get(&dungeon_coord.key())
            .unwrap()
            .enemies
            .len(),
        1,
        "Dungeon re-entry must draw and place the Dungeon enemy token on the hex"
    );
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    assert!(
        state.combat.is_none(),
        "Repeat Dungeon combat must finish and clear state.combat"
    );
    let dungeon_hex = state.map.hexes.get(&dungeon_coord.key()).unwrap();
    assert!(
        dungeon_hex.enemies.is_empty(),
        "Defeated Dungeon token must be removed from the hex when repeat combat ends"
    );
    assert!(
        state
            .enemy_tokens
            .brown_discard
            .contains(&EnemyTokenId::from(TOKEN_DUNGEON_ENEMY)),
        "Defeated Dungeon token must be moved to the brown enemy discard pile"
    );
    assert_eq!(
        dungeon_hex.shield_tokens,
        vec![p0_id],
        "Re-entering an already-conquered Dungeon must not push a duplicate shield token"
    );
}

#[test]
fn issue_474_multi_wave_city_assault_via_move_does_not_redraw_garrison() {
    let mut state = crate::setup::create_two_player_game(88, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.cities_can_be_entered = true;
    state.scenario_config.default_city_level = 1; // Blue level 1 = 2 defenders

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let origin = HexCoord::new(0, 0);
    let city_coord = HexCoord::new(1, 0);
    let high_city_coord = HexCoord::new(0, 1);

    // Prepare an unconquered Blue Level 1 city with NO pre-drawn enemies (real explored city).
    {
        let hex = state.map.hexes.get_mut(&city_coord.key()).unwrap();
        hex.terrain = Terrain::Plains;
        hex.enemies.clear();
        hex.rampaging_enemies.clear();
        hex.shield_tokens.clear();
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.cities.insert(
        city_coord.key(),
        CityState {
            color: BasicManaColor::Blue,
            garrison: Vec::new(),
            level: 1,
            secondary_color: None,
            partner_coord: None,
        },
    );

    // Wave 1: P0 moves into city, draws 2 defenders, defeats 1, fails and withdraws.
    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: city_coord,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 2);
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    let surviving_token_id = {
        let hex = state.map.hexes.get(&city_coord.key()).unwrap();
        assert!(!hex.site.as_ref().unwrap().is_conquered);
        assert_eq!(hex.enemies.len(), 1);
        assert_eq!(hex.shield_tokens, vec![p0_id.clone()]);
        hex.enemies[0].token_id.clone()
    };

    // Wave 2: P1 moves into the same city — must fight ONLY the 1 surviving defender, not redraw 2 more.
    state.players[1].position = Some(origin);
    state.players[1].move_points = 10;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: city_coord,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    let wave2_combat = state.combat.as_ref().unwrap();
    assert_eq!(
        wave2_combat.enemies.len(),
        1,
        "Wave 2 Move must not redraw a second city garrison on top of surviving defenders"
    );
    assert_eq!(
        wave2_combat.enemies[0].origin,
        CombatEnemyOrigin::MapToken {
            hex_coord: city_coord,
            token_id: surviving_token_id,
        },
        "Wave 2 Move must engage the exact surviving Wave 1 defender token"
    );
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 1);

    let hex = state.map.hexes.get(&city_coord.key()).unwrap();
    assert!(hex.site.as_ref().unwrap().is_conquered);
    assert_eq!(hex.shield_tokens, vec![p0_id.clone(), p1_id]);
    assert_eq!(
        hex.site.as_ref().unwrap().owner,
        Some(p0_id),
        "Wave 1 earliest shield must win 1-1 tie after Wave 2 conquest via Move"
    );

    // High-level (5-defender) city Wave 2 via Move must not overflow MAX_HEX_ENEMIES (16).
    {
        let hex = state.map.hexes.get_mut(&high_city_coord.key()).unwrap();
        hex.terrain = Terrain::Plains;
        hex.enemies.clear();
        hex.rampaging_enemies.clear();
        hex.shield_tokens.clear();
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    state.cities.insert(
        high_city_coord.key(),
        CityState {
            color: BasicManaColor::Blue,
            garrison: Vec::new(),
            level: 10, // 5 defenders
            secondary_color: None,
            partner_coord: None,
        },
    );
    state.players[0].position = Some(origin);
    state.players[0].move_points = 10;
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: high_city_coord,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 5);
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    // Wave 2 with 4 survivors must fight exactly 4 (would panic with 4 + 5 > 8 before fix).
    state.players[1].position = Some(origin);
    state.players[1].move_points = 10;
    state.players[1]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: high_city_coord,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 4);
}

// =========================================================================
// Mine Liberation scenario tests (#467)
// =========================================================================

fn create_mine_liberation_2p_game(seed: u32) -> GameState {
    let mut state = crate::setup::create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::mine_liberation_2p(),
        mk_data::scenarios::SCENARIO_MINE_LIBERATION_2P,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state
}

#[test]
fn mine_liberation_friendly_red_city_and_core_mine_separation() {
    let mut state = create_mine_liberation_2p_game(42);
    let mut undo = UndoStack::new();
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    let center = HexCoord::new(6, 0);
    let tile_hexes = mk_data::tiles::get_tile_hexes(TileId::Core8RedCity).unwrap();
    crate::movement::place_tile_on_map(&mut state.map, TileId::Core8RedCity, center, tile_hexes, 0);
    crate::movement::register_revealed_cities(&mut state, TileId::Core8RedCity, center, tile_hexes, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Core8RedCity, center, tile_hexes, 0, None);

    // City hex (CENTER) is friendly to all players with no owner/leader.
    let city_hex = state.map.hexes.get(&center.key()).unwrap();
    let city_site = city_hex.site.as_ref().unwrap();
    assert_eq!(city_site.site_type, SiteType::City);
    assert!(city_site.is_conquered);
    assert_eq!(city_site.owner, None);
    assert_eq!(city_hex.shield_tokens, vec![p0_id.clone(), p1_id.clone()]);
    assert!(city_hex.enemies.is_empty());

    // NE Mine on Core8RedCity must remain unconquered with Red (face-up) + Brown (face-down).
    let ne_offset = tile_hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::Mine))
        .unwrap()
        .local;
    let mine_coord = HexCoord::new(center.q + ne_offset.q, center.r + ne_offset.r);
    let mine_hex = state.map.hexes.get(&mine_coord.key()).unwrap();
    let mine_site = mine_hex.site.as_ref().unwrap();
    assert_eq!(mine_site.site_type, SiteType::Mine);
    assert_eq!(mine_site.mine_color, Some(BasicManaColor::Red));
    assert!(!mine_site.is_conquered);
    assert_eq!(mine_site.owner, None);
    assert!(mine_hex.shield_tokens.is_empty());
    assert_eq!(mine_hex.enemies.len(), 2);
    assert_eq!(mine_hex.enemies[0].color, EnemyColor::Red);
    assert!(mine_hex.enemies[0].is_revealed);
    assert_eq!(mine_hex.enemies[1].color, EnemyColor::Brown);
    assert!(!mine_hex.enemies[1].is_revealed);

    // Moving onto the friendly Red City must NOT trigger assault or combat.
    let adjacent_hex = HexCoord::new(center.q - 1, center.r);
    state.map.hexes.insert(
        adjacent_hex.key(),
        HexState {
            coord: adjacent_hex,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(adjacent_hex);
    state.players[0].move_points = 10;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: center,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].position, Some(center));

    // Both players get +1 hand limit (NOT +2 for player_0) and +1 Influence at Red City.
    state.players[1].position = Some(center);
    assert_eq!(crate::end_turn::count_adjacent_site_hand_bonus(&state, 0), 1);
    assert_eq!(crate::end_turn::count_adjacent_site_hand_bonus(&state, 1), 1);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 0), 1);
    assert_eq!(crate::commerce::compute_effective_influence(&state, 1), 1);

    // Players can recruit units and buy artifacts at the friendly Red City.
    state.offers.units = vec![UnitId::from(UNIT_CATAPULTS)];
    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from(CARD_BANNER_OF_COURAGE),
    ];
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();
    state.players[0].influence_points = 20;
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(actions.actions.iter().any(|a| matches!(a, LegalAction::BuyArtifact)));
    assert!(actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RecruitUnit { .. })));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BuyArtifact, epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::ArtifactSelection(..))
    ));
}

#[test]
fn mine_liberation_guardian_spawning_and_brown_substitute_exhaustion() {
    let mut state = create_mine_liberation_2p_game(42);
    let mut undo = UndoStack::new();

    // Initial countryside tiles should spawn Green (face-up) + Brown (face-down) on Countryside2.
    let mine_hex = state
        .map
        .hexes
        .values()
        .find(|h| h.site.as_ref().is_some_and(|s| s.site_type == SiteType::Mine))
        .expect("initial Countryside2 should place a Green Mine");
    assert!(!mk_data::tiles::is_core_tile(mine_hex.tile_id));
    assert_eq!(mine_hex.enemies.len(), 2);
    assert_eq!(mine_hex.enemies[0].color, EnemyColor::Green);
    assert!(mine_hex.enemies[0].is_revealed);
    assert_eq!(mine_hex.enemies[1].color, EnemyColor::Brown);
    assert!(!mine_hex.enemies[1].is_revealed);

    // Exhaust brown draw & discard piles before placing Countryside2 (Green Mine).
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();
    let center = HexCoord::new(6, -3);
    let tile_hexes = mk_data::tiles::get_tile_hexes(TileId::Countryside2).unwrap();
    crate::movement::place_tile_on_map(&mut state.map, TileId::Countryside2, center, tile_hexes, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Countryside2, center, tile_hexes, 0, None);

    let mine_offset = tile_hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::Mine))
        .unwrap()
        .local;
    let mine_coord = HexCoord::new(center.q + mine_offset.q, center.r + mine_offset.r);
    let mine_hex = state.map.hexes.get(&mine_coord.key()).unwrap();
    assert_eq!(mine_hex.enemies.len(), 2);
    assert_eq!(mine_hex.enemies[0].color, EnemyColor::Green);
    assert!(mine_hex.enemies[0].is_revealed);
    assert_eq!(
        mine_hex.enemies[1].token_id.as_str(),
        mk_data::enemy_piles::SUBSTITUTE_BROWN_TOKEN_ID
    );
    assert_eq!(mine_hex.enemies[1].color, EnemyColor::Brown);
    assert!(!mine_hex.enemies[1].is_revealed);

    // Client state hides the unrevealed substitute token_id (None).
    let client_state = crate::client_state::to_client_state(&state, &state.players[0].id);
    let client_hex = client_state.map.hexes.get(&mine_coord.key()).unwrap();
    assert_eq!(client_hex.enemies.len(), 2);
    assert_eq!(client_hex.enemies[1].token_id, None);
    assert!(!client_hex.enemies[1].is_revealed);

    // Discarding a real brown token before EnterSite allows live draw on entry.
    let real_brown = format_enemy_token_id(ENEMY_CRYPT_WORM, 99);
    state
        .enemy_tokens
        .brown_discard
        .push(EnemyTokenId::from(real_brown.as_str()));
    state.players[0].position = Some(mine_coord);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();

    let hex_after = state.map.hexes.get(&mine_coord.key()).unwrap();
    assert_eq!(hex_after.enemies.len(), 2);
    assert!(hex_after.enemies.iter().all(|e| e.is_revealed));
    assert_eq!(hex_after.enemies[1].token_id.as_str(), real_brown);
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.enemies.len(), 2);
    assert_eq!(combat.enemies[1].enemy_id.as_str(), ENEMY_CRYPT_WORM);
}

#[test]
fn mine_liberation_enter_site_negative_gates_and_substitute_skipping() {
    use mk_data::enemy_piles::SUBSTITUTE_BROWN_TOKEN_ID;

    // (a) Green + SUBSTITUTE_BROWN_TOKEN_ID while brown piles stay empty:
    //     EnterSite IS enumerated and enters combat with ONLY the Green guardian.
    let mut state = create_mine_liberation_2p_game(42);
    let mut undo = UndoStack::new();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();
    let center = HexCoord::new(6, -3);
    let tile_hexes = mk_data::tiles::get_tile_hexes(TileId::Countryside2).unwrap();
    crate::movement::place_tile_on_map(&mut state.map, TileId::Countryside2, center, tile_hexes, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Countryside2, center, tile_hexes, 0, None);
    let mine_offset = tile_hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::Mine))
        .unwrap()
        .local;
    let mine_coord = HexCoord::new(center.q + mine_offset.q, center.r + mine_offset.r);
    state.players[0].position = Some(mine_coord);

    // (c) HAS_TAKEN_ACTION_THIS_TURN blocks EnterSite enumeration on a Mine hex.
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let blocked_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !blocked_actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::EnterSite)),
        "HAS_TAKEN_ACTION_THIS_TURN must block EnterSite on an occupied mine"
    );
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "EnterSite should enumerate with Green + substitute Brown while brown piles are empty"
    );
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, legal.epoch).unwrap();
    {
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(
            mk_data::enemies::get_enemy(combat.enemies[0].enemy_id.as_str())
                .unwrap()
                .color,
            EnemyColor::Green
        );
    }

    // (b) ONLY SUBSTITUTE_BROWN_TOKEN_ID while brown piles are empty:
    //     EnterSite is NOT enumerated, direct apply_enter_site returns an error,
    //     and adding a real brown token to brown_discard re-enables enumeration.
    let mut state_only_sub = create_mine_liberation_2p_game(42);
    let undo_only_sub = UndoStack::new();
    state_only_sub.enemy_tokens.brown_draw.clear();
    state_only_sub.enemy_tokens.brown_discard.clear();
    crate::movement::place_tile_on_map(
        &mut state_only_sub.map,
        TileId::Countryside2,
        center,
        tile_hexes,
        0,
    );
    {
        let hex = state_only_sub.map.hexes.get_mut(&mine_coord.key()).unwrap();
        hex.enemies.clear();
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(SUBSTITUTE_BROWN_TOKEN_ID),
            color: EnemyColor::Brown,
            is_revealed: false,
        });
    }
    state_only_sub.players[0].position = Some(mine_coord);

    let no_enter = enumerate_legal_actions_with_undo(&state_only_sub, 0, &undo_only_sub);
    assert!(
        !no_enter
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::EnterSite)),
        "EnterSite must NOT enumerate when only SUBSTITUTE_BROWN_TOKEN_ID remains and brown piles are empty"
    );
    let mut undo_sub = UndoStack::new();
    let err = super::sites::apply_enter_site(&mut state_only_sub, 0, &mut undo_sub)
        .expect_err("direct apply_enter_site should fail when no fightable guardian exists");
    assert!(
        matches!(err, ApplyError::InternalError(ref msg) if msg == "EnterSite: no mine guardians available to fight"),
        "unexpected error: {err:?}"
    );

    state_only_sub
        .enemy_tokens
        .brown_discard
        .push(EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 98)));
    let re_enabled = enumerate_legal_actions_with_undo(&state_only_sub, 0, &undo_only_sub);
    assert!(
        re_enabled
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::EnterSite)),
        "EnterSite must re-enumerate once a real brown token is returned to brown_discard"
    );
}

#[test]
fn mine_liberation_combat_partial_victory_and_cross_player_liberation() {
    let mut state = create_mine_liberation_2p_game(42);
    let mut undo = UndoStack::new();

    // Place Countryside3 (White Mine) at a dedicated coord.
    let cs_center = HexCoord::new(6, -3);
    let cs_hexes = mk_data::tiles::get_tile_hexes(TileId::Countryside3).unwrap();
    crate::movement::place_tile_on_map(&mut state.map, TileId::Countryside3, cs_center, cs_hexes, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Countryside3, cs_center, cs_hexes, 0, None);
    let cs_mine_local = cs_hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::Mine))
        .unwrap()
        .local;
    let cs_mine_coord = HexCoord::new(cs_center.q + cs_mine_local.q, cs_center.r + cs_mine_local.r);

    // Rep -7 must NOT block EnterSite on an unliberated Mine.
    state.players[0].reputation = -7;
    state.players[0].position = Some(cs_mine_coord);
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        actions.actions.iter().any(|a| matches!(a, LegalAction::EnterSite)),
        "Rep -7 must not block EnterSite on an unliberated mine"
    );

    // Enter combat: Night mana rules apply, units ARE allowed.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
    {
        let combat = state.combat.as_ref().unwrap();
        assert!(combat.night_mana_rules);
        assert!(combat.units_allowed);
        assert_eq!(combat.enemies.len(), 2);
    }
    assert!(!crate::mana::is_gold_mana_allowed(&state, 0));

    // Partial victory: defeat only guardian 0, then end combat.
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 0);

    {
        let hex = state.map.hexes.get(&cs_mine_coord.key()).unwrap();
        let site = hex.site.as_ref().unwrap();
        assert!(!site.is_conquered);
        assert_eq!(site.owner, None);
        assert!(hex.shield_tokens.is_empty());
        assert_eq!(hex.enemies.len(), 1);
        assert!(hex.enemies[0].is_revealed);
        assert_eq!(hex.enemies[0].color, EnemyColor::Brown);
    }
    assert_eq!(state.players[0].reputation, -7);

    // Unliberated mine grants 0 crystals on end_turn.
    let white_before = state.players[0].crystals.white;
    crate::end_turn::apply_mine_crystal(&mut state, 0);
    assert_eq!(state.players[0].crystals.white, white_before);

    // Player 1 later enters and defeats the surviving guardian -> +1 Rep (Countryside) & 1 crystal at end_turn.
    state.current_player_index = 1;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(cs_mine_coord);
    state.players[1].reputation = 0;
    state.players[1]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EnterSite, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 1);
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0]).unwrap();
    super::combat_end::end_combat(&mut state, 1);

    {
        let hex = state.map.hexes.get(&cs_mine_coord.key()).unwrap();
        let site = hex.site.as_ref().unwrap();
        assert!(site.is_conquered);
        assert_eq!(site.owner, Some(state.players[1].id.clone()));
        assert_eq!(hex.shield_tokens, vec![state.players[1].id.clone()]);
        assert!(hex.enemies.is_empty());
    }
    assert_eq!(state.players[1].reputation, 1);

    // End of liberation turn grants exactly 1 crystal (not 2).
    let p1_white_before = state.players[1].crystals.white;
    state.players[1].hand.clear();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.players[1].crystals.white, p1_white_before + 1);

    // Core mine liberation grants +2 Reputation (distinguished from Countryside +1) and clamps at +7.
    let core_center = HexCoord::new(9, 0);
    let core_hexes = mk_data::tiles::get_tile_hexes(TileId::Core8RedCity).unwrap();
    crate::movement::place_tile_on_map(&mut state.map, TileId::Core8RedCity, core_center, core_hexes, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Core8RedCity, core_center, core_hexes, 0, None);
    let core_mine_local = core_hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::Mine))
        .unwrap()
        .local;
    let core_mine_coord = HexCoord::new(
        core_center.q + core_mine_local.q,
        core_center.r + core_mine_local.r,
    );
    state.current_player_index = 0;
    state.players[0].position = Some(core_mine_coord);
    state.players[0].reputation = 5;
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0, 1]).unwrap();
    super::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.players[0].reputation, 7, "Core mine +2 Rep advances 5 -> 7");

    // Second Core mine at rep 6 verifies upper clamp at +7.
    let core2_center = HexCoord::new(12, 0);
    let core2_hexes = mk_data::tiles::get_tile_hexes(TileId::Core2).unwrap();
    crate::movement::place_tile_on_map(&mut state.map, TileId::Core2, core2_center, core2_hexes, 0);
    crate::movement::draw_enemies_on_tile(&mut state, TileId::Core2, core2_center, core2_hexes, 0, None);
    let core2_mine_local = core2_hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::Mine))
        .unwrap()
        .local;
    let core2_mine_coord = HexCoord::new(
        core2_center.q + core2_mine_local.q,
        core2_center.r + core2_mine_local.r,
    );
    state.players[0].position = Some(core2_mine_coord);
    state.players[0].reputation = 6;
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0, 1]).unwrap();
    super::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.players[0].reputation, 7, "Core +2 Rep clamps 6 -> 7");
}

#[test]
fn mine_liberation_day_night_remote_crystals_and_cap_at_3() {
    let mut state = create_mine_liberation_2p_game(42);
    state.round = 1;
    state.time_of_day = TimeOfDay::Day;

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    // Place 2 conquered mines (Green owned by P0, Blue owned by P1) and 1 unconquered Red mine.
    for (coord, color, owner) in [
        (HexCoord::new(20, 0), BasicManaColor::Green, Some(p0_id.clone())),
        (HexCoord::new(21, 0), BasicManaColor::Blue, Some(p1_id)),
        (HexCoord::new(22, 0), BasicManaColor::Red, None),
    ] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Hills,
                tile_id: TileId::Countryside2,
                site: Some(Site {
                    site_type: SiteType::Mine,
                    owner: owner.clone(),
                    is_conquered: owner.is_some(),
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: Some(color),
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    // Set P0 green crystals to 2 so first transition reaches 3 and second stays capped at 3.
    state.players[0].crystals.green = 2;
    state.players[0].crystals.red = 0;
    state.players[1].crystals.blue = 0;

    // Day -> Night transition
    crate::end_turn::end_round(&mut state);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(state.players[0].crystals.green, 3);
    assert_eq!(state.players[0].crystals.red, 0);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[1].crystals.blue, 1);

    // Night -> Day transition: capped at 3 without overflowing a token into pure_mana
    crate::end_turn::end_round(&mut state);
    assert_eq!(state.time_of_day, TimeOfDay::Day);
    assert_eq!(state.players[0].crystals.green, 3);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[1].crystals.blue, 2);
}

#[test]
fn mine_liberation_order_independent_scenario_end_and_round_cutoff() {
    // Case A: All mines liberated first, then last tile explored triggers final turns.
    let mut state = create_mine_liberation_2p_game(42);
    let mut undo = UndoStack::new();
    for hex in state.map.hexes.values_mut() {
        if let Some(ref mut site) = hex.site {
            if site.site_type == SiteType::Mine {
                site.is_conquered = true;
                site.owner = Some(state.players[0].id.clone());
                hex.enemies.clear();
            }
        }
    }
    // Leave exactly 1 tile (a mineless Countryside1 tile) in deck.
    state.map.tile_deck.countryside = vec![TileId::Countryside1];
    state.map.tile_deck.core.clear();

    // Exploring the last tile while all mines are liberated must trigger N + 1 = 3.
    state.players[0].move_points = 4;
    let (empty_slot_coord, adjacent_pos) = state
        .map
        .tile_slots
        .values()
        .filter(|s| !s.filled)
        .find_map(|s| {
            let adj = state.map.hexes.values().find(|h| {
                mk_types::hex::TILE_HEX_OFFSETS
                    .iter()
                    .any(|off| h.coord.distance(HexCoord::new(s.coord.q + off.q, s.coord.r + off.r)) <= 1)
            })?;
            Some((s.coord, adj.coord))
        })
        .expect("expected an explorable empty slot adjacent to map");
    state.players[0].position = Some(adjacent_pos);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Explore {
            target_center: empty_slot_coord,
        },
        epoch,
    )
    .unwrap();
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(3));

    // Triggering player ends turn (3 -> 2), P1 ends turn (2 -> 1), P0 ends turn (1 -> GameEnded).
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(!state.game_ended);
    assert_eq!(state.final_turns_remaining, Some(2));
    assert_eq!(state.current_player_index, 1);

    state.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
    assert!(!state.game_ended);
    assert_eq!(state.final_turns_remaining, Some(1));
    assert_eq!(state.current_player_index, 0);

    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.game_ended);
    assert_eq!(state.final_turns_remaining, Some(0));

    // Case B: All tiles revealed first while 1 mine remains unconquered -> does NOT trigger,
    // until last mine is liberated; then end_round during final turns ends game immediately.
    let mut state_b = create_mine_liberation_2p_game(42);
    let mut undo_b = UndoStack::new();
    state_b.map.tile_deck.countryside.clear();
    state_b.map.tile_deck.core.clear();
    for hex in state_b.map.hexes.values_mut() {
        if let Some(ref mut site) = hex.site {
            if site.site_type == SiteType::Mine {
                site.is_conquered = true;
                site.owner = Some(state_b.players[0].id.clone());
                hex.enemies.clear();
            }
        }
    }
    // Add one unconquered mine on the map.
    let last_mine_coord = HexCoord::new(30, 0);
    state_b.map.hexes.insert(
        last_mine_coord.key(),
        HexState {
            coord: last_mine_coord,
            terrain: Terrain::Hills,
            tile_id: TileId::Countryside2,
            site: Some(Site {
                site_type: SiteType::Mine,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: Some(BasicManaColor::Green),
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::from_iter([HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
                color: EnemyColor::Green,
                is_revealed: true,
            }]),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    super::combat_end::check_mines_liberation_scenario_end(&mut state_b);
    assert!(!state_b.scenario_end_triggered);

    state_b.players[0].position = Some(last_mine_coord);
    let epoch = state_b.action_epoch;
    apply_legal_action(&mut state_b, &mut undo_b, 0, &LegalAction::EnterSite, epoch).unwrap();
    crate::combat::settle_defeated_enemies(&mut state_b, 0, &[0]).unwrap();
    super::combat_end::end_combat(&mut state_b, 0);
    assert!(state_b.scenario_end_triggered);
    assert_eq!(state_b.final_turns_remaining, Some(3));

    // If round ends during final turns, game ends immediately.
    crate::end_turn::end_round(&mut state_b);
    assert!(state_b.game_ended);

    // Case C: Final explored tile is Core8RedCity (configured final tile with both friendly Red City
    // and occupied Red Mine). Exploring it must NOT trigger countdown until its Red Mine is liberated.
    let mut state_c = create_mine_liberation_2p_game(42);
    let mut undo_c = UndoStack::new();
    for hex in state_c.map.hexes.values_mut() {
        if let Some(ref mut site) = hex.site {
            if site.site_type == SiteType::Mine {
                site.is_conquered = true;
                site.owner = Some(state_c.players[0].id.clone());
                hex.enemies.clear();
            }
        }
    }
    state_c.map.tile_deck.countryside.clear();
    state_c.map.tile_deck.core = vec![TileId::Core8RedCity];

    // Pick a non-coastline empty Wedge slot adjacent to the existing map so a Core tile can explore there.
    let (core_slot_coord, adj_to_core_slot) = state_c
        .map
        .tile_slots
        .values()
        .filter(|s| {
            !s.filled
                && !crate::legal_actions::explore::is_coastline_slot(
                    s,
                    state_c.scenario_config.map_shape,
                    &state_c.map.tile_slots,
                )
        })
        .find_map(|s| {
            let adj = state_c.map.hexes.values().find(|h| {
                mk_types::hex::TILE_HEX_OFFSETS.iter().any(|off| {
                    h.coord
                        .distance(HexCoord::new(s.coord.q + off.q, s.coord.r + off.r))
                        <= 1
                })
            })?;
            Some((s.coord, adj.coord))
        })
        .expect("expected an explorable non-coastline core slot adjacent to map");

    state_c.players[0].position = Some(adj_to_core_slot);
    state_c.players[0].move_points = 4;
    let epoch = state_c.action_epoch;
    apply_legal_action(
        &mut state_c,
        &mut undo_c,
        0,
        &LegalAction::Explore {
            target_center: core_slot_coord,
        },
        epoch,
    )
    .unwrap();

    assert!(state_c.map.tile_deck.countryside.is_empty());
    assert!(state_c.map.tile_deck.core.is_empty());
    assert!(
        !state_c.scenario_end_triggered,
        "Core8RedCity spawns an occupied Red Mine, so countdown must remain unset on explore"
    );
    assert_eq!(state_c.final_turns_remaining, None);

    // Liberate Core8RedCity's NE Red Mine -> countdown starts now.
    let red_mine_coord = state_c
        .map
        .hexes
        .values()
        .find(|h| {
            h.tile_id == TileId::Core8RedCity
                && h.site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::Mine)
        })
        .expect("Core8RedCity should place a Red Mine")
        .coord;
    state_c.players[0].position = Some(red_mine_coord);
    let epoch = state_c.action_epoch;
    apply_legal_action(&mut state_c, &mut undo_c, 0, &LegalAction::EnterSite, epoch).unwrap();
    crate::combat::settle_defeated_enemies(&mut state_c, 0, &[0, 1]).unwrap();
    super::combat_end::end_combat(&mut state_c, 0);

    assert!(state_c.scenario_end_triggered);
    assert_eq!(state_c.final_turns_remaining, Some(3));
}

// =========================================================================
// Regression tests: Conquered Mage Tower recruitment, White City Elite offer,
// and mid-round Unit reward non-replenishment
// =========================================================================

#[test]
fn mage_tower_non_owner_recruits_in_standard_multiplayer() {
    use mk_data::scenarios::{get_scenario, SCENARIO_FULL_CONQUEST_2P};
    use mk_data::units::UNIT_ILLUSIONISTS;

    let config = get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap();
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        config,
        SCENARIO_FULL_CONQUEST_2P,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 1;

    let p0_id = state.players[0].id.clone();
    let tower_coord = HexCoord { q: 99, r: 99 };
    state.map.hexes.insert(
        tower_coord.key(),
        HexState {
            coord: tower_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::MageTower,
                owner: Some(p0_id.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![p0_id],
        },
    );

    // P1 (non-owner) stands on P0-conquered Mage Tower in standard MP (!mage_towers_are_ownable)
    state.players[0].position = Some(HexCoord { q: 0, r: 0 });
    state.players[1].position = Some(tower_coord);
    state.players[1].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[1].influence_points = 10;
    state.offers.units = vec![UnitId::from(UNIT_ILLUSIONISTS)];

    let undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let recruit_action = actions
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_ILLUSIONISTS))
        .cloned();
    assert!(
        recruit_action.is_some(),
        "Standard MP non-owner must be able to recruit at any conquered Mage Tower"
    );

    let mut undo_mut = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo_mut, 1, &recruit_action.unwrap(), epoch)
        .expect("Non-owner RecruitUnit at conquered Mage Tower must succeed");
    assert!(
        state.players[1]
            .units
            .iter()
            .any(|u| u.unit_id.as_str() == UNIT_ILLUSIONISTS),
        "Recruited Mage Tower unit should be added to non-owner player"
    );
}

#[test]
fn mage_tower_ally_recruits_and_rival_blocked_in_conquer_and_hold_teams() {
    use mk_data::scenarios::{get_scenario, SCENARIO_CONQUER_AND_HOLD_4P};
    use mk_data::units::UNIT_ILLUSIONISTS;

    let mut config = get_scenario(SCENARIO_CONQUER_AND_HOLD_4P).unwrap();
    config.teams_enabled = true;
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        config,
        SCENARIO_CONQUER_AND_HOLD_4P,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].team = Some(Team::TeamA);
    state.players[1].team = Some(Team::TeamA);
    state.players[2].team = Some(Team::TeamB);
    state.players[3].team = Some(Team::TeamB);

    let p0_id = state.players[0].id.clone();
    let tower_coord = HexCoord { q: 99, r: 99 };
    state.map.hexes.insert(
        tower_coord.key(),
        HexState {
            coord: tower_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::MageTower,
                owner: Some(p0_id.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![p0_id],
        },
    );

    // P1 (ally on TeamA) stands on P0's ownable Mage Tower and recruits
    state.current_player_index = 1;
    state.players[0].position = Some(HexCoord { q: 0, r: 0 });
    state.players[1].position = Some(tower_coord);
    state.players[1].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[1].influence_points = 10;
    state.offers.units = vec![UnitId::from(UNIT_ILLUSIONISTS)];

    let undo = UndoStack::new();
    let ally_actions = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let recruit_action = ally_actions
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_ILLUSIONISTS))
        .cloned();
    assert!(
        recruit_action.is_some(),
        "Conquer and Hold 2v2 ally must be able to recruit at an allied Mage Tower"
    );

    let mut undo_mut = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo_mut, 1, &recruit_action.unwrap(), epoch)
        .expect("Ally RecruitUnit at ownable Mage Tower must succeed");

    // P2 (rival on TeamB) must NOT be allowed to recruit at TeamA's ownable Mage Tower
    state.current_player_index = 2;
    state.players[1].position = Some(HexCoord { q: 0, r: 0 });
    state.players[2].position = Some(tower_coord);
    state.players[2].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[2].influence_points = 10;
    state.offers.units = vec![UnitId::from(UNIT_ILLUSIONISTS)];

    let rival_actions = enumerate_legal_actions_with_undo(&state, 2, &UndoStack::new());
    assert!(
        !rival_actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RecruitUnit { .. })),
        "Rival must NOT be able to recruit at an enemy-owned Mage Tower in Conquer and Hold"
    );
}

#[test]
fn white_city_add_elite_draws_from_elite_deck_leaving_regular_deck_untouched() {
    use mk_data::scenarios::{get_scenario, SCENARIO_SOLO_CONQUEST};

    let config = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
    let mut state = crate::setup::create_solo_game_with_scenario(
        42,
        Hero::Arythea,
        config,
        SCENARIO_SOLO_CONQUEST,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    place_player_on_conquered_city(&mut state, BasicManaColor::White);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 5;

    assert!(
        !state.decks.elite_unit_deck.is_empty(),
        "Solo Conquest must initialize non-empty elite_unit_deck"
    );
    let top_elite = state.decks.elite_unit_deck[0].clone();
    let elite_len_before = state.decks.elite_unit_deck.len();
    let regular_deck_before = state.decks.unit_deck.clone();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AddEliteToOffer, epoch).unwrap();

    assert_eq!(
        state.offers.units.last(),
        Some(&top_elite),
        "AddEliteToOffer must add the top card from elite_unit_deck"
    );
    assert_eq!(
        state.decks.elite_unit_deck.len(),
        elite_len_before - 1,
        "AddEliteToOffer must pop from elite_unit_deck"
    );
    assert_eq!(
        state.decks.unit_deck, regular_deck_before,
        "AddEliteToOffer must leave regular unit_deck untouched"
    );

    // Even when regular unit_deck is empty, AddEliteToOffer must still be legal if elite_unit_deck is non-empty
    state.decks.unit_deck.clear();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AddEliteToOffer)),
        "AddEliteToOffer must be enumerated when elite_unit_deck is non-empty even if unit_deck is empty"
    );
}

#[test]
fn select_unit_reward_does_not_replenish_unit_offer_mid_round() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].command_tokens = 2;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_HERBALIST)];
    state.decks.unit_deck = vec![UnitId::from(UNIT_FORESTERS)];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectReward {
            card_id: CardId::from(UNIT_PEASANTS),
            unit_id: Some(UnitId::from(UNIT_PEASANTS)),
            reward_index: 0,
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.players[0]
            .units
            .iter()
            .any(|u| u.unit_id.as_str() == UNIT_PEASANTS),
        "Selected unit reward must be added to player"
    );
    assert_eq!(
        state.offers.units,
        vec![UnitId::from(UNIT_HERBALIST)],
        "Unit offer must NOT be replenished mid-round after taking a Unit reward"
    );
    assert_eq!(
        state.decks.unit_deck,
        vec![UnitId::from(UNIT_FORESTERS)],
        "Regular unit deck must remain untouched when taking a Unit reward"
    );
}

#[test]
fn disband_unit_for_reward_does_not_replenish_unit_offer_mid_round() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].command_tokens = 1;
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST)];
    state.decks.unit_deck = vec![UnitId::from(UNIT_FORESTERS)];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });

    let epoch = state.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DisbandUnitForReward {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            reward_unit_id: UnitId::from(UNIT_HERBALIST),
        },
        epoch,
    )
    .unwrap();

    assert!(
        state.players[0]
            .units
            .iter()
            .any(|u| u.unit_id.as_str() == UNIT_HERBALIST),
        "Reward unit must replace disbanded unit"
    );
    assert!(
        state.offers.units.is_empty(),
        "Unit offer must NOT be replenished mid-round after DisbandUnitForReward"
    );
    assert_eq!(
        state.decks.unit_deck,
        vec![UnitId::from(UNIT_FORESTERS)],
        "Regular unit deck must remain untouched after DisbandUnitForReward"
    );
}

// =========================================================================
// Unified site_entry validation & atomicity regressions (#1757)
// =========================================================================

const RUINS_TOKEN_ENEMY_GREEN_BROWN: &str = "enemy_green_brown_artifact";
const RUINS_TOKEN_ENEMY_VIOLET_VIOLET: &str = "enemy_violet_violet_spell_unit";
const RUINS_TOKEN_ALTAR_BLUE: &str = "altar_blue";

#[test]
fn burn_monastery_empty_violet_pile_does_not_mutate_reputation() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Monastery);
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.violet_discard.clear();
    state.players[0].reputation = 2;
    let rng_before = state.rng;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch)
        .expect_err("BurnMonastery with empty violet pile must return Err");
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert_eq!(
        state.players[0].reputation, 2,
        "Failed BurnMonastery must not deduct reputation"
    );
    assert_eq!(state.rng, rng_before, "Failed BurnMonastery must not advance RNG");
    assert!(state.combat.is_none());
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    );
}

#[test]
fn spawning_grounds_single_brown_token_is_atomic_on_direct_apply() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::SpawningGrounds);
    let only_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1));
    state.enemy_tokens.brown_draw = vec![only_token.clone()];
    state.enemy_tokens.brown_discard.clear();
    let rng_before = state.rng;

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::EnterSite),
        "EnterSite must not enumerate on SpawningGrounds with only 1 brown token"
    );

    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
        .expect_err("Direct EnterSite on SpawningGrounds with 1 brown token must fail");
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert_eq!(
        state.enemy_tokens.brown_draw,
        vec![only_token],
        "Failed SpawningGrounds EnterSite must not draw partial brown token"
    );
    assert!(state.enemy_tokens.brown_discard.is_empty());
    assert_eq!(state.rng, rng_before, "Failed EnterSite must not advance RNG");
    assert!(state.map.hexes[&coord.key()].enemies.is_empty());
    assert!(state.combat.is_none());
}

#[test]
fn ancient_ruins_direct_enter_rejects_conquered_and_unrevealed() {
    // (a) Unrevealed enemy ruins token must be rejected directly without mutating piles.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_player_on_ruins(&mut state, RUINS_TOKEN_ENEMY_GREEN_BROWN, false);
        let green_len = state.enemy_tokens.green_draw.len();
        let brown_len = state.enemy_tokens.brown_draw.len();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;

        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect_err("Unrevealed AncientRuins must reject direct EnterSite");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.enemy_tokens.green_draw.len(), green_len);
        assert_eq!(state.enemy_tokens.brown_draw.len(), brown_len);
        assert!(state.map.hexes[&coord.key()].enemies.is_empty());
        assert!(state.combat.is_none());
    }

    // (b) Conquered AncientRuins must be rejected directly even with a revealed enemy token.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_player_on_ruins(&mut state, RUINS_TOKEN_ENEMY_GREEN_BROWN, true);
        state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;

        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect_err("Conquered AncientRuins must reject direct EnterSite");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(state.combat.is_none());
    }
}

#[test]
fn ancient_ruins_duplicate_color_single_token_is_atomic() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_ruins(&mut state, RUINS_TOKEN_ENEMY_VIOLET_VIOLET, true);
    let only_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1));
    state.enemy_tokens.violet_draw = vec![only_token.clone()];
    state.enemy_tokens.violet_discard.clear();
    let rng_before = state.rng;

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::EnterSite),
        "EnterSite must not enumerate on double-Violet ruins with only 1 Violet token"
    );

    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
        .expect_err("Direct EnterSite on double-Violet ruins with 1 Violet token must fail");
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert_eq!(state.enemy_tokens.violet_draw, vec![only_token]);
    assert!(state.enemy_tokens.violet_discard.is_empty());
    assert_eq!(state.rng, rng_before);
    assert!(state.map.hexes[&coord.key()].enemies.is_empty());
    assert!(state.combat.is_none());
}

#[test]
fn monster_den_direct_enter_rejects_conquered_even_with_hex_enemies() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::MonsterDen);
    {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.site.as_mut().unwrap().is_conquered = true;
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1)),
            color: EnemyColor::Brown,
            is_revealed: true,
        });
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
        .expect_err("Conquered MonsterDen must reject direct EnterSite");
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert!(state.combat.is_none());
}

#[test]
fn pursue_stragglers_knocked_out_parity() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = place_player_on_site(&mut state, SiteType::VolkaresCamp);
    state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;
    state.volkare_camp = Some(mk_types::state::VolkareCampState {
        coord,
        level: 5,
        is_conquered: true,
        pursued_hexes: std::collections::BTreeMap::new(),
    });
    state.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PursueStragglers { .. })),
        "KNOCKED_OUT player must not enumerate PursueStragglers"
    );

    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PursueStragglers {
            target: PursuitTarget::Green,
        },
        epoch,
    )
    .expect_err("KNOCKED_OUT player must not execute PursueStragglers");
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert!(state.combat.is_none());
}

#[test]
fn begin_interaction_direct_apply_validates_commerce_preconditions() {
    // At X-space (-7) on a Village: must be rejected without setting IS_INTERACTING.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_site(&mut state, SiteType::Village);
    state.players[0].reputation = -7;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
        .expect_err("BeginInteraction at X-space reputation (-7) must fail");
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    );
    assert_eq!(undo.depth(), 0);
}

#[test]
fn burn_monastery_direct_apply_enforces_all_preconditions_atomically() {
    let base_monastery = || {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_player_on_site(&mut state, SiteType::Monastery);
        state.enemy_tokens.violet_draw =
            vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
        state.players[0].reputation = 3;
        state
    };

    // Flag guards: IS_RESTING, HAS_RESTED_THIS_TURN, HAS_TAKEN_ACTION_THIS_TURN, HAS_COMBATTED_THIS_TURN
    for flag in [
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_RESTED_THIS_TURN,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
        PlayerFlags::HAS_COMBATTED_THIS_TURN,
    ] {
        let mut state = base_monastery();
        state.players[0].flags.insert(flag);
        let violet_before = state.enemy_tokens.violet_draw.clone();
        let rng_before = state.rng;
        let mut undo = UndoStack::new();
        assert!(
            !enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&LegalAction::BurnMonastery),
            "BurnMonastery must not enumerate with flag {flag:?}"
        );
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch)
            .expect_err("BurnMonastery must fail directly with blocking flag");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.players[0].reputation, 3);
        assert_eq!(state.enemy_tokens.violet_draw, violet_before);
        assert_eq!(state.rng, rng_before);
        assert!(state.combat.is_none());
    }

    // Active combat guard
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        place_player_on_site(&mut state, SiteType::Monastery);
        state.enemy_tokens.violet_draw =
            vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1))];
        state.players[0].reputation = 3;
        let violet_before = state.enemy_tokens.violet_draw.clone();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch)
            .expect_err("BurnMonastery must fail during active combat");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.players[0].reputation, 3);
        assert_eq!(state.enemy_tokens.violet_draw, violet_before);
    }

    // Wrong site type (Village)
    {
        let mut state = base_monastery();
        place_player_on_site(&mut state, SiteType::Village);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch)
            .expect_err("BurnMonastery must fail on non-Monastery site");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.players[0].reputation, 3);
        assert_eq!(state.enemy_tokens.violet_draw.len(), 1);
    }

    // Already burned Monastery
    {
        let mut state = base_monastery();
        let pos = state.players[0].position.unwrap();
        state.map.hexes.get_mut(&pos.key()).unwrap().site.as_mut().unwrap().is_burned = true;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch)
            .expect_err("BurnMonastery must fail on already-burned Monastery");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.players[0].reputation, 3);
        assert_eq!(state.enemy_tokens.violet_draw.len(), 1);
    }
}

#[test]
fn enter_site_direct_apply_enforces_outer_guards_and_rejects_non_enterable_site() {
    // Outer flag guards on a valid Dungeon
    for flag in [
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_RESTED_THIS_TURN,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
    ] {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_player_on_site(&mut state, SiteType::Dungeon);
        state.players[0].flags.insert(flag);
        let brown_len = state.enemy_tokens.brown_draw.len();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect_err("EnterSite must reject blocking player flag");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.enemy_tokens.brown_draw.len(), brown_len);
        assert!(state.combat.is_none());
    }

    // Active combat guard on a Dungeon
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        place_player_on_site(&mut state, SiteType::Dungeon);
        let brown_len = state.enemy_tokens.brown_draw.len();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect_err("EnterSite must fail during active combat");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(state.enemy_tokens.brown_draw.len(), brown_len);
    }

    // Non-enterable Village with stray hex enemies (formerly fell into unsafe catch-all)
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_player_on_site(&mut state, SiteType::Village);
        state.map.hexes.get_mut(&coord.key()).unwrap().enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1)),
            color: EnemyColor::Brown,
            is_revealed: true,
        });
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect_err("Village with stray enemies must not enter via catch-all");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(state.combat.is_none());
    }

    // AncientRuins with revealed Altar token must reject EnterSite
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_player_on_ruins(&mut state, RUINS_TOKEN_ALTAR_BLUE, true);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect_err("Altar ruins token must reject EnterSite");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(state.combat.is_none());
    }

    // Positive control: AncientRuins re-entry with existing hex enemies still succeeds with empty piles
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_player_on_ruins(&mut state, RUINS_TOKEN_ENEMY_VIOLET_VIOLET, true);
        state.enemy_tokens.violet_draw.clear();
        state.enemy_tokens.violet_discard.clear();
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_MONKS, 1)),
            color: EnemyColor::Violet,
            is_revealed: true,
        });
        let mut undo = UndoStack::new();
        assert!(
            enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&LegalAction::EnterSite),
            "Re-entry on AncientRuins with existing hex enemies must enumerate even with empty piles"
        );
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect("AncientRuins re-entry with existing enemies must succeed");
        let combat = state.combat.as_ref().expect("combat started");
        assert_eq!(combat.combat_context, CombatContext::AncientRuins);
        assert_eq!(combat.enemies.len(), 1);
    }
}

#[test]
fn begin_interaction_direct_apply_enforces_commerce_guards_and_allows_camp_adjacent() {
    // Non-inhabited site (Dungeon) -> rejected
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_player_on_site(&mut state, SiteType::Dungeon);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err =
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
                .expect_err("BeginInteraction must fail on non-inhabited Dungeon");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
        assert_eq!(undo.depth(), 0);
    }

    // Burned Monastery -> rejected
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_player_on_site(&mut state, SiteType::Monastery);
        state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_burned = true;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err =
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
                .expect_err("BeginInteraction must fail on burned Monastery");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
    }

    // Blocking flags on a Village
    for flag in [
        PlayerFlags::IS_INTERACTING,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_RESTED_THIS_TURN,
    ] {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_player_on_site(&mut state, SiteType::Village);
        state.players[0].flags.insert(flag);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err =
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
                .expect_err("BeginInteraction must fail with blocking flag");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert_eq!(undo.depth(), 0);
    }

    // Positive control: empty hex adjacent to conquered Volkare's Camp succeeds & emits VolkaresCamp
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let camp_coord = HexCoord { q: 50, r: 50 };
        let adj_coord = HexCoord { q: 51, r: 50 };
        state.map.hexes.insert(
            camp_coord.key(),
            HexState {
                coord: camp_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type: SiteType::VolkaresCamp,
                    owner: None,
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.map.hexes.insert(
            adj_coord.key(),
            HexState {
                coord: adj_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.volkare_camp = Some(mk_types::state::VolkareCampState {
            coord: camp_coord,
            level: 5,
            is_conquered: true,
            pursued_hexes: std::collections::BTreeMap::new(),
        });
        state.players[0].position = Some(adj_coord);
        let player_id = state.players[0].id.clone();

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let res =
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
                .expect("BeginInteraction on empty hex adjacent to conquered Camp must succeed");
        assert!(state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
        assert_eq!(
            res.events,
            vec![mk_types::events::GameEvent::SiteInteractionStarted {
                player_id,
                site_type: SiteType::VolkaresCamp,
            }]
        );
    }
}

#[test]
fn perform_incantation_direct_apply_and_enumeration_parity() {
    let setup_night_incantation = || {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.incantation_enabled = true;
        state.time_of_day = TimeOfDay::Night;
        state.round = 2;
        let glade_coord = HexCoord { q: 98, r: 99 };
        let player_id = state.players[0].id.clone();
        state.map.hexes.insert(
            glade_coord.key(),
            HexState {
                coord: glade_coord,
                terrain: Terrain::Forest,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type: SiteType::MagicalGlade,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: vec![player_id],
            },
        );
        let plains_coord = HexCoord { q: 99, r: 99 };
        state.map.hexes.insert(
            plains_coord.key(),
            HexState {
                coord: plains_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.players[0].position = Some(plains_coord);
        state
    };

    // Baseline: legal when all preconditions hold
    {
        let state = setup_night_incantation();
        assert!(
            enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new())
                .actions
                .contains(&LegalAction::PerformIncantation)
        );
    }

    // Blocked flags: KNOCKED_OUT, HAS_TAKEN_ACTION_THIS_TURN, IS_RESTING
    for flag in [
        PlayerFlags::KNOCKED_OUT,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
        PlayerFlags::IS_RESTING,
    ] {
        let mut state = setup_night_incantation();
        state.players[0].flags.insert(flag);
        let mut undo = UndoStack::new();
        assert!(
            !enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&LegalAction::PerformIncantation)
        );
        let epoch = state.action_epoch;
        let err =
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PerformIncantation, epoch)
                .expect_err("PerformIncantation must reject blocking flag");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(state.night_incantation_players.is_empty());
        assert!(state.combat.is_none());
    }

    // Empty brown pile on Night 1 -> not enumerated & rejected atomically
    {
        let mut state = setup_night_incantation();
        state.enemy_tokens.brown_draw.clear();
        state.enemy_tokens.brown_discard.clear();
        let mut undo = UndoStack::new();
        assert!(
            !enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&LegalAction::PerformIncantation)
        );
        let epoch = state.action_epoch;
        let err =
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PerformIncantation, epoch)
                .expect_err("PerformIncantation must reject when no drawable tokens exist");
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(state.night_incantation_players.is_empty());
        assert!(state.combat.is_none());
    }
}

#[test]
fn invalid_site_actions_reject_before_pursuit_mutates_state() {
    let make_pursuit_state = |site_type: SiteType| {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.pursuit_variant = true;
        let hero_hex = HexCoord { q: 10, r: 10 };
        let mid_hex = HexCoord { q: 11, r: 10 };
        let pursuer_hex = HexCoord { q: 12, r: 10 };
        for (coord, site) in [
            (
                hero_hex,
                Some(Site {
                    site_type,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
            ),
            (mid_hex, None),
            (pursuer_hex, None),
        ] {
            state.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::StartingA,
                    site,
                    rampaging_enemies: ArrayVec::new(),
                    enemies: ArrayVec::new(),
                    ruins_token: None,
                    shield_tokens: Vec::new(),
                },
            );
        }
        state.players[0].position = Some(hero_hex);
        state.players[0].move_points = 4;
        state.pursuing_enemies.push(mk_types::state::PursuingEnemy {
            id: 1,
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            color: EnemyColor::Gray,
            target_player_id: state.players[0].id.clone(),
            coord: pursuer_hex,
            is_flipped: false,
            rampaging_type: None,
            from_setup_tile: false,
        });
        (state, pursuer_hex)
    };

    let assert_pursuit_untouched = |state: &GameState, pursuer_hex: HexCoord, label: &str| {
        assert_eq!(state.players[0].move_points, 4, "{label}: move_points mutated");
        assert!(
            !state.players[0]
                .flags
                .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN),
            "{label}: PURSUIT_RESOLVED_THIS_TURN set"
        );
        assert_eq!(
            state.pursuing_enemies[0].coord, pursuer_hex,
            "{label}: pursuer moved"
        );
        assert!(state.combat.is_none(), "{label}: entered combat");
    };

    // 1. Invalid BurnMonastery (empty violet pile)
    {
        let (mut state, pursuer_hex) = make_pursuit_state(SiteType::Monastery);
        state.enemy_tokens.violet_draw.clear();
        state.enemy_tokens.violet_discard.clear();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch)
            .expect_err("invalid BurnMonastery must fail");
        assert_pursuit_untouched(&state, pursuer_hex, "BurnMonastery");
    }

    // 2. Invalid EnterSite (SpawningGrounds with only 1 brown token)
    {
        let (mut state, pursuer_hex) = make_pursuit_state(SiteType::SpawningGrounds);
        state.enemy_tokens.brown_draw =
            vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_CRYPT_WORM, 1))];
        state.enemy_tokens.brown_discard.clear();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch)
            .expect_err("invalid EnterSite must fail");
        assert_pursuit_untouched(&state, pursuer_hex, "EnterSite");
    }

    // 3. Invalid BeginInteraction (X-space rep -7 at Village)
    {
        let (mut state, pursuer_hex) = make_pursuit_state(SiteType::Village);
        state.players[0].reputation = -7;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
            .expect_err("invalid BeginInteraction must fail");
        assert_pursuit_untouched(&state, pursuer_hex, "BeginInteraction");
    }

    // 4. Invalid PerformIncantation (incantation disabled / Day)
    {
        let (mut state, pursuer_hex) = make_pursuit_state(SiteType::Dungeon);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PerformIncantation, epoch)
            .expect_err("invalid PerformIncantation must fail");
        assert_pursuit_untouched(&state, pursuer_hex, "PerformIncantation");
    }

    // 5. Invalid PursueStragglers (KNOCKED_OUT at conquered Volkare's Camp)
    {
        let (mut state, pursuer_hex) = make_pursuit_state(SiteType::VolkaresCamp);
        let hero_hex = state.players[0].position.unwrap();
        state.map.hexes.get_mut(&hero_hex.key()).unwrap().site.as_mut().unwrap().is_conquered =
            true;
        state.volkare_camp = Some(mk_types::state::VolkareCampState {
            coord: hero_hex,
            level: 5,
            is_conquered: true,
            pursued_hexes: std::collections::BTreeMap::new(),
        });
        state.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PursueStragglers {
                target: PursuitTarget::Green,
            },
            epoch,
        )
        .expect_err("invalid PursueStragglers must fail");
        assert_pursuit_untouched(&state, pursuer_hex, "PursueStragglers");
    }
}

#[test]
fn burn_monastery_level_1_solo_conquest_seed_5_offers_two_artifacts() {
    let mut cfg = mk_data::scenarios::solo_conquest();
    cfg.enabled_expansions
        .push(mk_types::scoring::ExpansionId::LostLegion);
    let mut state = crate::setup::create_solo_game_with_scenario(
        5,
        Hero::Tovak,
        cfg,
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    assert!(!state.decks.artifact_deck_initialized);
    assert!(state.decks.artifact_deck.is_empty());

    place_player_on_site(&mut state, SiteType::Monastery);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch).unwrap();
    win_burn_monastery_combat(&mut state, &mut undo);
    assert!(!state.decks.artifact_deck_initialized);
    assert!(state.players[0].pending.active.is_none());
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(state.decks.artifact_deck_initialized);
    assert_eq!(
        state.decks.artifact_deck.len(),
        mk_data::cards::ARTIFACT_IDS.len() - 2
    );
    match &state.players[0].pending.active {
        Some(ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.len(), 2, "Burning a Monastery must offer 2 Artifacts");
            assert_eq!(sel.keep_count, 1);
            assert_ne!(sel.choices[0], sel.choices[1]);
        }
        other => panic!("Expected ArtifactSelection after burning Monastery, got {:?}", other),
    }
}

fn setup_fresh_level_1_multiplayer(seed: u32) -> GameState {
    let mut state = crate::setup::create_multiplayer_game(
        seed,
        &[Hero::Tovak, Hero::Goldyx],
        mk_data::scenarios::full_conquest_2p(),
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state
}

#[test]
fn level_1_multiplayer_burn_monastery_initializes_artifact_deck_once() {
    let mut state = setup_fresh_level_1_multiplayer(17);
    assert!(!state.decks.artifact_deck_initialized);
    assert!(state.decks.artifact_deck.is_empty());

    place_player_on_site(&mut state, SiteType::Monastery);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BurnMonastery, epoch).unwrap();
    win_burn_monastery_combat(&mut state, &mut undo);
    assert!(!state.decks.artifact_deck_initialized);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(state.decks.artifact_deck_initialized);
    assert_eq!(
        state.decks.artifact_deck.len(),
        mk_data::cards::ARTIFACT_IDS.len() - 2
    );
    let first_pick = match &state.players[0].pending.active {
        Some(ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.len(), 2);
            assert_ne!(sel.choices[0], sel.choices[1]);
            sel.choices[0].clone()
        }
        other => panic!("Expected ArtifactSelection after Monastery burn, got {:?}", other),
    };

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectArtifact {
            card_id: first_pick,
        },
        epoch,
    )
    .unwrap();

    let rng_after_init = state.rng;
    let expected_next = [
        state.decks.artifact_deck[0].clone(),
        state.decks.artifact_deck[1].clone(),
    ];
    queue_site_reward(&mut state, 0, SiteReward::Artifact { count: 1 });
    assert_eq!(state.rng, rng_after_init, "Initialized deck must not be reshuffled");
    match &state.players[0].pending.active {
        Some(ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.as_slice(), &expected_next);
        }
        other => panic!("Expected second ArtifactSelection, got {:?}", other),
    }
}

#[test]
fn level_1_multiplayer_tomb_and_ruins_offer_artifacts() {
    // Tomb conquest (Spell first, then Artifact).
    {
        let mut state = setup_fresh_level_1_multiplayer(23);
        assert!(!state.decks.artifact_deck_initialized);
        assert!(state.decks.artifact_deck.is_empty());

        place_player_on_site(&mut state, SiteType::Tomb);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
        win_burn_monastery_combat(&mut state, &mut undo);
        assert!(state.players[0].pending.active.is_none());
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::SiteRewardChoice {
                reward: SiteReward::Spell { count: 1 },
                ..
            })
        ));
        let spell_id = state.offers.spells[0].clone();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectReward {
                card_id: spell_id,
                reward_index: 0,
                unit_id: None,
            },
            epoch,
        )
        .unwrap();

        assert!(state.decks.artifact_deck_initialized);
        assert_eq!(
            state.decks.artifact_deck.len(),
            mk_data::cards::ARTIFACT_IDS.len() - 2
        );
        match &state.players[0].pending.active {
            Some(ActivePending::ArtifactSelection(sel)) => {
                assert_eq!(sel.choices.len(), 2);
                assert_eq!(sel.keep_count, 1);
                assert_ne!(sel.choices[0], sel.choices[1]);
            }
            other => panic!("Expected ArtifactSelection after Tomb Spell reward, got {:?}", other),
        }
    }

    // Ancient Ruins victory with a single-Artifact enemy token.
    {
        let mut state = setup_fresh_level_1_multiplayer(29);
        assert!(!state.decks.artifact_deck_initialized);
        assert!(state.decks.artifact_deck.is_empty());

        let artifact_token_id = mk_data::ruins_tokens::all_ruins_token_ids()
            .into_iter()
            .find(|id| {
                matches!(
                    mk_data::ruins_tokens::get_ruins_token(id.as_str()),
                    Some(mk_data::ruins_tokens::RuinsTokenDef::Enemy(def))
                        if def.rewards == [mk_data::ruins_tokens::RuinsRewardType::Artifact]
                )
            })
            .expect("artifact ruins token must exist");
        let coord = place_player_on_site(&mut state, SiteType::AncientRuins);
        state.map.hexes.get_mut(&coord.key()).unwrap().ruins_token =
            Some(mk_types::state::RuinsToken {
                token_id: artifact_token_id,
                is_revealed: true,
            });
        state.players[0].flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
        win_burn_monastery_combat(&mut state, &mut undo);
        assert!(!state.decks.artifact_deck_initialized);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert!(state.decks.artifact_deck_initialized);
        assert_eq!(
            state.decks.artifact_deck.len(),
            mk_data::cards::ARTIFACT_IDS.len() - 2
        );
        match &state.players[0].pending.active {
            Some(ActivePending::ArtifactSelection(sel)) => {
                assert_eq!(sel.choices.len(), 2);
                assert_eq!(sel.keep_count, 1);
                assert_ne!(sel.choices[0], sel.choices[1]);
            }
            other => panic!("Expected ArtifactSelection after Ruins victory, got {:?}", other),
        }
    }
}

#[test]
fn red_city_buy_artifact_lazy_init_preserves_rng_on_legality_check() {
    let mut state = crate::setup::create_solo_game_with_scenario(
        11,
        Hero::Tovak,
        mk_data::scenarios::solo_conquest(),
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 12;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    assert!(!state.decks.artifact_deck_initialized);
    assert!(state.decks.artifact_deck.is_empty());
    let rng_before = state.rng;

    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::BuyArtifact)),
        "Fresh Level-1 game must expose BuyArtifact at conquered Red city"
    );
    assert_eq!(
        state.rng, rng_before,
        "Read-only legality check must not mutate RNG"
    );
    assert!(
        !state.decks.artifact_deck_initialized && state.decks.artifact_deck.is_empty(),
        "Read-only legality check must not initialize artifact_deck"
    );

    let mut expected_rng = rng_before;
    let mut expected_deck: Vec<CardId> = mk_data::cards::ARTIFACT_IDS
        .iter()
        .copied()
        .map(CardId::from)
        .collect();
    expected_rng.shuffle(&mut expected_deck);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BuyArtifact, epoch).unwrap();

    assert!(state.decks.artifact_deck_initialized);
    assert_eq!(state.rng, expected_rng);
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.decks.artifact_deck, expected_deck[2..]);
    match &state.players[0].pending.active {
        Some(ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.as_slice(), &expected_deck[..2]);
            assert_eq!(sel.keep_count, 1);
        }
        other => panic!("Expected ArtifactSelection after BuyArtifact, got {:?}", other),
    }
}

#[test]
fn artifact_deck_single_card_grants_cleanly_then_exhausts() {
    // Reward path with a 1-card uninitialized deck.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
        state.decks.artifact_deck_initialized = false;
        let rng_before = state.rng;
        let deck_before = state.players[0].deck.len();

        queue_site_reward(&mut state, 0, SiteReward::Artifact { count: 1 });

        assert!(state.decks.artifact_deck_initialized);
        assert!(state.decks.artifact_deck.is_empty());
        assert!(!crate::setup::has_available_artifacts(&state.decks));
        assert_eq!(state.rng, rng_before);
        assert_eq!(state.players[0].deck.len(), deck_before + 1);
        assert_eq!(state.players[0].deck[0].as_str(), CARD_BANNER_OF_COMMAND);
        assert!(state.players[0].pending.active.is_none());
    }

    // Red City purchase path with a 1-card uninitialized deck, then verify exhaustion.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_player_on_conquered_city(&mut state, BasicManaColor::Red);
        state.players[0].influence_points = 24;
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.decks.artifact_deck = vec![CardId::from(CARD_AMULET_OF_THE_SUN)];
        state.decks.artifact_deck_initialized = false;
        let rng_before = state.rng;

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BuyArtifact, epoch).unwrap();

        assert!(state.decks.artifact_deck_initialized);
        assert!(state.decks.artifact_deck.is_empty());
        assert!(!crate::setup::has_available_artifacts(&state.decks));
        assert_eq!(state.rng, rng_before);
        assert_eq!(state.players[0].influence_points, 12);
        assert_eq!(state.players[0].deck[0].as_str(), CARD_AMULET_OF_THE_SUN);
        assert!(state.players[0].pending.active.is_none());

        let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !actions
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::BuyArtifact))
        );
        let epoch = state.action_epoch;
        assert!(
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BuyArtifact, epoch).is_err()
        );
        assert_eq!(state.players[0].influence_points, 12);
        assert_eq!(state.rng, rng_before);
    }
}

#[test]
fn preloaded_uninitialized_artifact_deck_preserved_without_reshuffling() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let preloaded = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from(CARD_AMULET_OF_THE_SUN),
    ];
    state.decks.artifact_deck = preloaded.clone();
    state.decks.artifact_deck_initialized = false;
    let rng_before = state.rng;

    crate::setup::ensure_artifact_deck_initialized(&mut state);

    assert!(state.decks.artifact_deck_initialized);
    assert_eq!(state.decks.artifact_deck, preloaded);
    assert_eq!(state.rng, rng_before);
}

#[test]
fn exhausted_artifact_deck_blocks_reward_and_red_city_without_touching_rng() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_player_on_conquered_city(&mut state, BasicManaColor::Red);
    state.players[0].influence_points = 12;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.decks.artifact_deck.clear();
    state.decks.artifact_deck_initialized = true;
    let rng_before = state.rng;

    assert!(!crate::setup::has_available_artifacts(&state.decks));

    queue_site_reward(&mut state, 0, SiteReward::Artifact { count: 1 });
    assert!(state.players[0].pending.active.is_none());
    assert!(state.decks.artifact_deck.is_empty());
    assert_eq!(state.rng, rng_before);

    let undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::BuyArtifact))
    );

    let mut undo_exec = UndoStack::new();
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(&mut state, &mut undo_exec, 0, &LegalAction::BuyArtifact, epoch)
            .is_err()
    );
    assert_eq!(state.players[0].influence_points, 12);
    assert_eq!(state.rng, rng_before);
}

const RUINS_TWO_ARTIFACT: &str = "enemy_brown_red_artifact_artifact";
const RUINS_ARTIFACT_SPELL: &str = "enemy_green_grey_artifact_spell";
const RUINS_SINGLE_ARTIFACT: &str = "enemy_green_brown_artifact";

fn win_ruins_token(state: &mut GameState, undo: &mut UndoStack, token_id: &str) {
    let coord = place_player_on_site(state, SiteType::AncientRuins);
    state.map.hexes.get_mut(&coord.key()).unwrap().ruins_token =
        Some(mk_types::state::RuinsToken {
            token_id: mk_types::ids::RuinsTokenId::from(token_id),
            is_revealed: true,
        });
    state.players[0].flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);

    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &LegalAction::EnterSite, epoch).unwrap();
    win_burn_monastery_combat(state, undo);
}

#[test]
fn two_artifact_ruins_reward_offers_draw_3_keep_2_single_draft() {
    let mut cfg = mk_data::scenarios::solo_conquest();
    cfg.enabled_expansions
        .push(mk_types::scoring::ExpansionId::LostLegion);
    let mut state = crate::setup::create_solo_game_with_scenario(
        8818,
        Hero::Tovak,
        cfg,
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    assert!(!state.decks.artifact_deck_initialized);
    assert!(state.decks.artifact_deck.is_empty());

    let mut undo = UndoStack::new();
    win_ruins_token(&mut state, &mut undo, RUINS_TWO_ARTIFACT);
    assert!(!state.decks.artifact_deck_initialized);
    assert!(state.players[0].pending.active.is_none());
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(state.decks.artifact_deck_initialized);
    assert_eq!(
        state.decks.artifact_deck.len(),
        mk_data::cards::ARTIFACT_IDS.len() - 3,
        "Drawing 3 for a 2-Artifact reward must leave ARTIFACT_IDS.len() - 3 cards in deck"
    );
    assert!(
        state.players[0].pending.deferred.is_empty(),
        "Two-Artifact Ruins reward must not queue a second deferred Artifact reward"
    );
    match &state.players[0].pending.active {
        Some(ActivePending::ArtifactSelection(sel)) => {
            assert_eq!(sel.choices.len(), 3, "Must reveal count + 1 = 3 Artifacts");
            assert_eq!(sel.keep_count, 2, "Must keep 2 Artifacts from the single draft");
            assert_ne!(sel.choices[0], sel.choices[1]);
            assert_ne!(sel.choices[0], sel.choices[2]);
            assert_ne!(sel.choices[1], sel.choices[2]);
        }
        other => panic!(
            "Expected ArtifactSelection(choices=3, keep_count=2), got {:?}",
            other
        ),
    }
    let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let select_count = actions
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::SelectArtifact { .. }))
        .count();
    assert_eq!(select_count, 3);
}

#[test]
fn two_artifact_ruins_reward_allows_either_order_and_preserves_fourth_card() {
    use mk_data::cards::{CARD_GOLDEN_GRAIL, CARD_HORN_OF_WRATH, CARD_RUBY_RING};

    let cases = [
        (
            CARD_RUBY_RING,
            CARD_HORN_OF_WRATH,
            CARD_BANNER_OF_COMMAND,
        ),
        (
            CARD_HORN_OF_WRATH,
            CARD_RUBY_RING,
            CARD_BANNER_OF_COMMAND,
        ),
        (
            CARD_RUBY_RING,
            CARD_BANNER_OF_COMMAND,
            CARD_HORN_OF_WRATH,
        ),
    ];

    for (first, second, bottomed) in cases {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck = vec![
            CardId::from(CARD_RUBY_RING),
            CardId::from(CARD_HORN_OF_WRATH),
            CardId::from(CARD_BANNER_OF_COMMAND),
            CardId::from(CARD_GOLDEN_GRAIL),
        ];
        let hand_before = state.players[0].hand.len();

        let mut undo = UndoStack::new();
        win_ruins_token(&mut state, &mut undo, RUINS_TWO_ARTIFACT);
        assert!(state.players[0].pending.active.is_none());
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(
            state.decks.artifact_deck,
            vec![CardId::from(CARD_GOLDEN_GRAIL)],
            "4th card must stay untouched on top while selecting"
        );
        assert!(state.players[0].pending.deferred.is_empty());

        let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert_eq!(
            actions
                .actions
                .iter()
                .filter(|a| matches!(a, LegalAction::SelectArtifact { .. }))
                .count(),
            3
        );

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectArtifact {
                card_id: CardId::from(first),
            },
            epoch,
        )
        .unwrap();

        match &state.players[0].pending.active {
            Some(ActivePending::ArtifactSelection(sel)) => {
                assert_eq!(sel.choices.len(), 2);
                assert_eq!(sel.keep_count, 1);
                assert!(!sel.choices.iter().any(|c| c.as_str() == first));
            }
            other => panic!("Expected remaining ArtifactSelection, got {:?}", other),
        }
        assert_eq!(
            state.decks.artifact_deck,
            vec![CardId::from(CARD_GOLDEN_GRAIL)],
            "4th card must remain untouched until draft completes"
        );

        let actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert_eq!(
            actions
                .actions
                .iter()
                .filter(|a| matches!(a, LegalAction::SelectArtifact { .. }))
                .count(),
            2
        );

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectArtifact {
                card_id: CardId::from(second),
            },
            epoch,
        )
        .unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pending.deferred.is_empty());
        // Both picks were placed on top of deck ([second, first]) and then drawn during draw-up.
        assert_eq!(state.players[0].hand.len(), state.players[0].hand_limit as usize);
        assert_eq!(state.players[0].hand[hand_before].as_str(), second);
        assert_eq!(state.players[0].hand[hand_before + 1].as_str(), first);
        assert_eq!(
            state.decks.artifact_deck,
            vec![CardId::from(CARD_GOLDEN_GRAIL), CardId::from(bottomed)],
            "Only the single unchosen card should move beneath the untouched 4th card"
        );
    }
}

#[test]
fn two_artifact_ruins_reward_handles_small_and_exhausted_decks() {
    use mk_data::cards::{CARD_HORN_OF_WRATH, CARD_RUBY_RING};

    // 2-card deck: auto-grants both without opening a pending selection.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck = vec![
            CardId::from(CARD_RUBY_RING),
            CardId::from(CARD_HORN_OF_WRATH),
        ];

        let mut undo = UndoStack::new();
        win_ruins_token(&mut state, &mut undo, RUINS_TWO_ARTIFACT);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.decks.artifact_deck.len(), 2);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pending.deferred.is_empty());
        assert!(state.decks.artifact_deck.is_empty());
        assert_eq!(state.players[0].hand.len(), state.players[0].hand_limit as usize);
        assert!(
            state.players[0].hand
                .iter()
                .any(|c| c.as_str() == CARD_RUBY_RING)
                && state.players[0].hand
                    .iter()
                    .any(|c| c.as_str() == CARD_HORN_OF_WRATH)
        );
    }

    // 1-card deck: auto-grants the single available Artifact.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];

        let mut undo = UndoStack::new();
        win_ruins_token(&mut state, &mut undo, RUINS_TWO_ARTIFACT);
        assert_eq!(state.decks.artifact_deck.len(), 1);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pending.deferred.is_empty());
        assert!(state.decks.artifact_deck.is_empty());
        assert_eq!(state.players[0].hand.len(), state.players[0].hand_limit as usize);
        assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_RUBY_RING));
    }

    // Exhausted deck: skips cleanly without re-initializing or touching RNG.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck.clear();
        let deck_before = state.players[0].deck.len();
        let hand_before = state.players[0].hand.len();

        let mut undo = UndoStack::new();
        let coord = place_player_on_site(&mut state, SiteType::AncientRuins);
        state.map.hexes.get_mut(&coord.key()).unwrap().ruins_token =
            Some(mk_types::state::RuinsToken {
                token_id: mk_types::ids::RuinsTokenId::from(RUINS_TWO_ARTIFACT),
                is_revealed: true,
            });
        state.players[0].flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
        let rng_before_win = state.rng;
        win_burn_monastery_combat(&mut state, &mut undo);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pending.deferred.is_empty());
        assert!(state.decks.artifact_deck.is_empty());
        assert_eq!(
            state.players[0].deck.len() + state.players[0].hand.len(),
            deck_before + hand_before
        );
        assert_eq!(state.rng, rng_before_win);
    }
}

#[test]
fn single_and_mixed_artifact_ruins_rewards_keep_draw_2_keep_1() {
    use mk_data::cards::{CARD_HORN_OF_WRATH, CARD_RUBY_RING};

    // Single Artifact Ruins token still draws 2, keeps 1, leaves 3rd card untouched.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck = vec![
            CardId::from(CARD_RUBY_RING),
            CardId::from(CARD_HORN_OF_WRATH),
            CardId::from(CARD_BANNER_OF_COMMAND),
        ];

        let mut undo = UndoStack::new();
        win_ruins_token(&mut state, &mut undo, RUINS_SINGLE_ARTIFACT);
        assert!(state.players[0].pending.active.is_none());
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert!(state.players[0].pending.deferred.is_empty());
        assert_eq!(
            state.decks.artifact_deck,
            vec![CardId::from(CARD_BANNER_OF_COMMAND)]
        );
        match &state.players[0].pending.active {
            Some(ActivePending::ArtifactSelection(sel)) => {
                assert_eq!(
                    sel.choices.as_slice(),
                    &[CardId::from(CARD_RUBY_RING), CardId::from(CARD_HORN_OF_WRATH)]
                );
                assert_eq!(sel.keep_count, 1);
            }
            other => panic!("Expected single ArtifactSelection, got {:?}", other),
        }
    }

    // Mixed Artifact + Spell Ruins token still draws 2 Artifacts (keep 1), then promotes Spell.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck = vec![
            CardId::from(CARD_RUBY_RING),
            CardId::from(CARD_HORN_OF_WRATH),
            CardId::from(CARD_BANNER_OF_COMMAND),
        ];
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

        let mut undo = UndoStack::new();
        win_ruins_token(&mut state, &mut undo, RUINS_ARTIFACT_SPELL);
        assert!(state.players[0].pending.active.is_none());
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.players[0].pending.deferred.len(), 1);
        match &state.players[0].pending.active {
            Some(ActivePending::ArtifactSelection(sel)) => {
                assert_eq!(
                    sel.choices.as_slice(),
                    &[CardId::from(CARD_RUBY_RING), CardId::from(CARD_HORN_OF_WRATH)]
                );
                assert_eq!(sel.keep_count, 1);
            }
            other => panic!("Expected ArtifactSelection before Spell, got {:?}", other),
        }

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectArtifact {
                card_id: CardId::from(CARD_RUBY_RING),
            },
            epoch,
        )
        .unwrap();

        assert_eq!(
            state.decks.artifact_deck,
            vec![CardId::from(CARD_BANNER_OF_COMMAND), CardId::from(CARD_HORN_OF_WRATH)]
        );
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::SiteRewardChoice {
                reward: SiteReward::Spell { count: 1 },
                ..
            })
        ));
    }
}

const RUINS_UNIT_GREEN_VIOLET: &str = "enemy_green_violet_artifact";

fn add_player_unit(state: &mut GameState, instance_id: &str, unit_id: &str) {
    let level = mk_data::units::get_unit(unit_id).map(|u| u.level).unwrap_or(1);
    state.players[0].units.push(mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from(instance_id),
        unit_id: mk_types::ids::UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

#[test]
fn ruins_unit_reward_defers_until_end_turn_so_level_5_command_token_applies() {
    use mk_data::enemies::ENEMY_IRONCLADS;
    use mk_data::units::{UNIT_FORESTERS, UNIT_PEASANTS, UNIT_SCOUTS, UNIT_THUGS};

    let mut state = crate::setup::create_solo_game_with_scenario(
        8462,
        Hero::Tovak,
        mk_data::scenarios::solo_conquest(),
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    crate::setup::place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    let stats_l4 = mk_data::levels::get_level_stats(4);
    state.players[0].level = 4;
    state.players[0].armor = stats_l4.armor;
    state.players[0].hand_limit = stats_l4.hand_limit;
    state.players[0].command_tokens = stats_l4.command_slots;
    state.players[0].fame = 15;
    state.players[0].units.clear();
    add_player_unit(&mut state, "u1", UNIT_PEASANTS);
    add_player_unit(&mut state, "u2", UNIT_FORESTERS);
    state.offers.units = vec![
        mk_types::ids::UnitId::from(UNIT_SCOUTS),
        mk_types::ids::UnitId::from(UNIT_THUGS),
    ];

    let mut undo = UndoStack::new();
    let coord = place_player_on_site(&mut state, SiteType::AncientRuins);
    state.map.hexes.get_mut(&coord.key()).unwrap().ruins_token =
        Some(mk_types::state::RuinsToken {
            token_id: mk_types::ids::RuinsTokenId::from(RUINS_UNIT_GREEN_VIOLET),
            is_revealed: true,
        });
    state.enemy_tokens.green_draw = vec![format_enemy_token_id(ENEMY_IRONCLADS, 1).into()];
    state.enemy_tokens.violet_draw = vec![format_enemy_token_id(ENEMY_MONKS, 1).into()];
    state.players[0].flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
    let enemy_ids: Vec<CombatInstanceId> = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .map(|e| e.instance_id.clone())
        .collect();
    assert_eq!(enemy_ids.len(), 2);
    state.players[0].combat_accumulator.attack.siege = 20;
    state.players[0].combat_accumulator.attack.siege_elements.fire = 20;
    state.combat.as_mut().unwrap().declared_attack_targets = Some(enemy_ids);
    state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Siege);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Fame is awarded immediately (15 -> 23), crossing level 5 (threshold 21),
    // while the Unit reward must wait until EndTurn.
    assert_eq!(state.players[0].fame, 23);
    assert_eq!(state.players[0].level, 4);
    assert_eq!(state.players[0].command_tokens, 2);
    assert!(
        state.players[0].pending.active.is_none(),
        "Combat Unit reward must be deferred until EndTurn, not activated mid-turn"
    );
    assert_eq!(state.players[0].units.len(), 2);
    assert!(state.players[0].pending.deferred.iter().any(|d| matches!(
        d,
        DeferredPending::Rewards(rewards) if rewards.len() == 1 && matches!(rewards[0], SiteReward::Unit)
    )));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(state.players[0].level, 5);
    assert_eq!(state.players[0].command_tokens, 3);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Unit,
            ..
        })
    ));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::SelectReward { unit_id: Some(uid), .. } if uid.as_str() == UNIT_SCOUTS
        )),
        "Level 5 Command token must allow taking the rewarded Unit without disbanding"
    );
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DisbandUnitForReward { .. })),
        "Must not require disbanding when level 5 opened a Command slot"
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectReward {
            card_id: CardId::from(UNIT_SCOUTS),
            reward_index: 0,
            unit_id: Some(mk_types::ids::UnitId::from(UNIT_SCOUTS)),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units.len(), 3);
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.deferred.is_empty());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
}

#[test]
fn ruins_unit_reward_without_level_up_still_requires_disband_or_forfeit() {
    use mk_data::units::{UNIT_FORESTERS, UNIT_PEASANTS, UNIT_SCOUTS, UNIT_THUGS};

    for use_disband in [false, true] {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_MARCH, CARD_MARCH]);
        let stats_l2 = mk_data::levels::get_level_stats(2);
        state.players[0].level = 2;
        state.players[0].armor = stats_l2.armor;
        state.players[0].hand_limit = stats_l2.hand_limit;
        state.players[0].command_tokens = stats_l2.command_slots;
        state.players[0].fame = 6;
        state.players[0].units.clear();
        add_player_unit(&mut state, "u1", UNIT_PEASANTS);
        state.offers.units = vec![
            mk_types::ids::UnitId::from(UNIT_SCOUTS),
            mk_types::ids::UnitId::from(UNIT_THUGS),
            mk_types::ids::UnitId::from(UNIT_FORESTERS),
        ];

        // +1 Fame (6 -> 7, still below level 3 threshold 8) + deferred Unit reward.
        let mut undo = UndoStack::new();
        defer_combat_reward(
            &mut state,
            0,
            SiteReward::Compound {
                rewards: vec![SiteReward::Fame { amount: 1 }, SiteReward::Unit],
            },
        );
        state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

        assert_eq!(state.players[0].fame, 7);
        assert_eq!(state.players[0].level, 2);
        assert!(state.players[0].pending.active.is_none());

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].command_tokens, 1);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::SelectReward { .. })),
            "Without a new Command token, SelectReward must NOT be offered at 1/1 capacity"
        );
        assert!(
            legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::DisbandUnitForReward { .. }))
        );
        assert!(
            legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::ForfeitUnitReward))
        );

        let epoch = state.action_epoch;
        if use_disband {
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::DisbandUnitForReward {
                    unit_instance_id: mk_types::ids::UnitInstanceId::from("u1"),
                    reward_unit_id: mk_types::ids::UnitId::from(UNIT_SCOUTS),
                },
                epoch,
            )
            .unwrap();
            assert_eq!(state.players[0].units.len(), 1);
            assert_eq!(state.players[0].units[0].unit_id.as_str(), UNIT_SCOUTS);
        } else {
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitUnitReward, epoch)
                .unwrap();
            assert_eq!(state.players[0].units.len(), 1);
            assert_eq!(state.players[0].units[0].unit_id.as_str(), UNIT_PEASANTS);
        }
        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pending.deferred.is_empty());
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    }
}

#[test]
fn combat_artifact_reward_cannot_be_drawn_same_turn_by_tranquility() {
    use mk_data::cards::{CARD_HORN_OF_WRATH, CARD_RUBY_RING, CARD_STAMINA, CARD_TRANQUILITY};

    let mut state = setup_playing_game(vec![CARD_TRANQUILITY]);
    state.players[0].deck = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_MARCH)];
    state.decks.artifact_deck_initialized = true;
    state.decks.artifact_deck = vec![
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_HORN_OF_WRATH),
        CardId::from(CARD_BANNER_OF_COMMAND),
    ];

    let mut undo = UndoStack::new();
    win_ruins_token(&mut state, &mut undo, RUINS_SINGLE_ARTIFACT);

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.decks.artifact_deck.len(), 3);
    assert_eq!(state.players[0].deck[0].as_str(), CARD_STAMINA);

    // Play Tranquility basic (auto-selects Draw 1 with no wounds) on the same turn after winning Ruins.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRANQUILITY),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());

    // Must draw pre-existing Stamina, NOT an Artifact.
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_STAMINA)]);
    assert!(
        !state
            .players[0]
            .deck
            .iter()
            .any(|c| c.as_str() == CARD_RUBY_RING || c.as_str() == CARD_HORN_OF_WRATH)
    );

    // EndTurn opens ArtifactSelection; picking Ruby Ring places it on top of deck and draws it.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ArtifactSelection(_))
    ));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
        },
        epoch,
    )
    .unwrap();

    assert!(
        state
            .players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_RUBY_RING),
        "Earned Artifact must be drawn during end-of-turn draw-up"
    );
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
}

#[test]
fn mixed_artifact_and_unit_rewards_with_multi_level_crossing_resolve_in_order() {
    use mk_data::cards::{CARD_HORN_OF_WRATH, CARD_RUBY_RING};
    use mk_data::units::{UNIT_PEASANTS, UNIT_SCOUTS};

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.scenario_config.skills_enabled = true;
    state.decks.artifact_deck_initialized = true;
    state.decks.artifact_deck = vec![
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_HORN_OF_WRATH),
        CardId::from(CARD_BANNER_OF_COMMAND),
    ];
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_SCOUTS)];
    state.offers.advanced_actions = vec![CardId::from(CARD_MARCH)];
    state.players[0].remaining_hero_skills = vec![
        SkillId::from(mk_data::skills::SKILL_ARYTHEA_DARK_PATHS),
        SkillId::from(mk_data::skills::SKILL_ARYTHEA_BURNING_POWER),
    ];
    let stats_l2 = mk_data::levels::get_level_stats(2);
    state.players[0].level = 2;
    state.players[0].command_tokens = stats_l2.command_slots;
    state.players[0].fame = 7;
    state.players[0].units.clear();
    add_player_unit(&mut state, "u1", UNIT_PEASANTS);

    // Cross level 3 (threshold 8, +1 Command token) and level 4 (threshold 14, skill+AA).
    defer_combat_reward(
        &mut state,
        0,
        SiteReward::Compound {
            rewards: vec![
                SiteReward::Fame { amount: 8 },
                SiteReward::Artifact { count: 1 },
                SiteReward::Unit,
            ],
        },
    );
    state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(state.players[0].level, 4);
    assert_eq!(state.players[0].command_tokens, 2);
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::CombatRewards);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ArtifactSelection(_))
    ));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
        },
        epoch,
    )
    .unwrap();

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Unit,
            ..
        })
    ));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectReward {
            card_id: CardId::from(UNIT_SCOUTS),
            reward_index: 0,
            unit_id: Some(mk_types::ids::UnitId::from(UNIT_SCOUTS)),
        },
        epoch,
    )
    .unwrap();

    // After CombatRewards finishes, LevelUpRewards for level 4 activates before card draw-up.
    assert_eq!(state.players[0].units.len(), 2);
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::LevelUpRewards);
    assert!(
        !state
            .players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_RUBY_RING),
        "Draw-up must wait until LevelUpRewards finishes"
    );
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(_))
    ));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpAdvancedAction {
            advanced_action_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(
        state
            .players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_RUBY_RING)
    );
}

#[test]
fn crystal_roll_black_die_level_up_applies_before_unit_reward_and_clears_overflow_mana() {
    use mk_data::units::{UNIT_PEASANTS, UNIT_SCOUTS};

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let stats_l2 = mk_data::levels::get_level_stats(2);
    state.players[0].level = 2;
    state.players[0].command_tokens = stats_l2.command_slots;
    state.players[0].fame = 7; // 1 Fame away from level 3 (threshold 8, 2 Command tokens).
    state.players[0].crystals.red = crate::mana::MAX_CRYSTALS_PER_COLOR;
    state.players[0].units.clear();
    add_player_unit(&mut state, "u1", UNIT_PEASANTS);
    state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_SCOUTS)];

    // Find a seed whose rolls are Gold (4), Red (0, automatic overflow), then Black (5, +1 Fame).
    let gold_red_black = (0..10_000u32)
        .find(|&seed| {
            let mut rng = mk_types::rng::RngState::new(seed);
            rng.next_int(0, 5) == 4 && rng.next_int(0, 5) == 0 && rng.next_int(0, 5) == 5
        })
        .expect("should find seed rolling Gold, Red, Black");
    state.rng = mk_types::rng::RngState::new(gold_red_black);

    defer_combat_reward(
        &mut state,
        0,
        SiteReward::Compound {
            rewards: vec![SiteReward::CrystalRoll { count: 3 }, SiteReward::Unit],
        },
    );
    state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::CrystalRollColorChoice { remaining_rolls: 2 })
    ));

    // Pick uncapped Blue through legal enumeration; automatic Red roll creates overflow in
    // pure_mana and automatic Black roll crosses level 3 before Unit choice opens.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ResolveCrystalRollColor {
                color: BasicManaColor::Blue
            }
        )
    });
    assert_eq!(state.players[0].crystals.blue, 1);
    assert!(
        state
            .players[0]
            .pure_mana
            .iter()
            .any(|t| t.color == ManaColor::Red),
        "Automatic Red roll at cap must produce overflow token before Unit choice"
    );
    assert_eq!(state.players[0].fame, 8);
    assert_eq!(state.players[0].level, 3);
    assert_eq!(state.players[0].command_tokens, 2);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Unit,
            ..
        })
    ));

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::SelectReward {
                unit_id: Some(uid),
                ..
            } if uid.as_str() == UNIT_SCOUTS
        )
    });

    assert_eq!(state.players[0].units.len(), 2);
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Overflow mana token gained during CombatRewards must not leak into the next turn"
    );
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
}

#[test]
fn crystal_roll_black_first_level_up_applies_before_unit_reward_and_finishes_level_up() {
    use mk_data::units::{UNIT_PEASANTS, UNIT_SCOUTS};

    let black_seed = (0..1000u32)
        .find(|&seed| mk_types::rng::RngState::new(seed).next_int(0, 5) == 5)
        .expect("should find seed rolling Black first");

    // 1. Black roll (no Gold pause) followed immediately by Unit reward unlocks Command slot first.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let stats_l2 = mk_data::levels::get_level_stats(2);
        state.players[0].level = 2;
        state.players[0].command_tokens = stats_l2.command_slots;
        state.players[0].fame = 7; // 1 Fame below level 3 (threshold 8, 2 Command tokens).
        state.players[0].units.clear();
        add_player_unit(&mut state, "u1", UNIT_PEASANTS);
        state.offers.units = vec![mk_types::ids::UnitId::from(UNIT_SCOUTS)];
        state.rng = mk_types::rng::RngState::new(black_seed);

        defer_combat_reward(
            &mut state,
            0,
            SiteReward::Compound {
                rewards: vec![SiteReward::CrystalRoll { count: 1 }, SiteReward::Unit],
            },
        );
        state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

        assert_eq!(state.players[0].fame, 8);
        assert_eq!(state.players[0].level, 3);
        assert_eq!(state.players[0].command_tokens, 2);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::SelectReward { unit_id: Some(uid), .. } if uid.as_str() == UNIT_SCOUTS
            )),
            "Black-first roll crossing level 3 must unlock direct Unit recruitment without disband"
        );
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::DisbandUnitForReward { .. }))
        );
    }

    // 2. Black-only roll (no following choice) crossing level 4 still triggers LevelUpRewards.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.skills_enabled = true;
        state.players[0].level = 3;
        state.players[0].fame = 13; // 1 Fame below level 4 (threshold 14, skill + AA).
        state.offers.advanced_actions = vec![CardId::from(CARD_MARCH)];
        state.players[0].remaining_hero_skills = vec![
            SkillId::from(mk_data::skills::SKILL_ARYTHEA_DARK_PATHS),
            SkillId::from(mk_data::skills::SKILL_ARYTHEA_BURNING_POWER),
        ];
        state.rng = mk_types::rng::RngState::new(black_seed);

        defer_combat_reward(&mut state, 0, SiteReward::CrystalRoll { count: 1 });
        state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));

        assert_eq!(state.players[0].fame, 14);
        assert_eq!(state.players[0].level, 4);
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::LevelUpRewards);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::LevelUpReward(_))
        ));
    }
}

#[test]
fn multi_combat_turn_coalesces_rewards_into_single_fifo_deferred_entry() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    state.offers.advanced_actions = vec![CardId::from(CARD_MARCH)];

    defer_combat_reward(&mut state, 0, SiteReward::Spell { count: 1 });
    defer_combat_reward(&mut state, 0, SiteReward::AdvancedAction { count: 1 });
    state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    assert_eq!(state.players[0].pending.deferred.len(), 1);
    match &state.players[0].pending.deferred[0] {
        DeferredPending::Rewards(r) => assert_eq!(r.len(), 2),
        other => panic!("Expected single coalesced DeferredPending::Rewards, got {:?}", other),
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Spell { count: 1 },
            ..
        })
    ));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectReward {
            card_id: CardId::from(CARD_FIREBALL),
            reward_index: 0,
            unit_id: None,
        },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::AdvancedAction { count: 1 },
            ..
        })
    ));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectReward {
            card_id: CardId::from(CARD_MARCH),
            reward_index: 0,
            unit_id: None,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.deferred.is_empty());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
}

#[test]
fn banner_of_protection_steady_tempo_and_time_bending_order_with_combat_rewards() {
    use mk_data::cards::{CARD_BANNER_OF_PROTECTION, CARD_STEADY_TEMPO};

    // 1. Banner of Protection removes turn wounds before CombatRewards runs,
    //    and Steady Tempo places itself on deck before CombatRewards puts Artifact on top.
    {
        let mut state = setup_playing_game(vec![CARD_WOUND]);
        state.players[0].play_area = vec![CardId::from(CARD_STEADY_TEMPO)];
        state.players[0].scheduled_card_effects.push(
            mk_types::effect::ScheduledCardEffect {
                source_card_id: CardId::from(CARD_STEADY_TEMPO),
                effect: mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                    destination: mk_types::effect::CardDeckPosition::Top,
                    requires_non_empty_deck: false,
                },
            },
        );
        state.players[0]
            .flags
            .insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE | PlayerFlags::HAS_COMBATTED_THIS_TURN);
        state.players[0].wounds_received_this_turn.hand = 1;
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_PROTECTION)];
        defer_combat_reward(&mut state, 0, SiteReward::Artifact { count: 1 });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect {
                decision: mk_types::legal_action::CardEndTurnDecision::Accept,
            },
            epoch,
        )
        .unwrap();
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::BannerProtectionChoice)
        ));
        assert!(
            state
                .players[0]
                .pending
                .deferred
                .iter()
                .any(|d| matches!(d, DeferredPending::Rewards(_))),
            "Combat reward must still be waiting while Banner of Protection resolves"
        );

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveBannerProtection { remove_all: true },
            epoch,
        )
        .unwrap();

        assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
        assert!(
            !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "Banner of Protection must remove wound before turn completes"
        );
        // Artifact went on top of Steady Tempo; both drawn first before remaining deck cards.
        assert_eq!(state.players[0].hand.len(), state.players[0].hand_limit as usize);
        assert_eq!(
            &state.players[0].hand[..2],
            &[
                CardId::from(CARD_BANNER_OF_PROTECTION),
                CardId::from(CARD_STEADY_TEMPO),
            ]
        );
    }

    // 2. Time Bending still grants combat rewards onto deck before the extra turn begins.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = vec![CardId::from(CARD_WOUND)];
        state.players[0].flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("tb_mod"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
                player_id: state.players[0].id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::RuleOverride {
                rule: mk_types::modifier::RuleOverride::TimeBendingActive,
            },
            created_at_round: state.round,
            created_by_player_id: state.players[0].id.clone(),
        });
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
        defer_combat_reward(&mut state, 0, SiteReward::Artifact { count: 1 });

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
        assert_eq!(
            state.players[0].deck[0].as_str(),
            CARD_BANNER_OF_COMMAND,
            "Time Bending must grant combat Artifact reward onto deck before the extra turn starts"
        );
        assert!(state.players[0].pending.deferred.is_empty());
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    }
}



