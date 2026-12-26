//! Integration tests for the Action Upgrades (Deck Building) variant (`#492`).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_AMULET_OF_THE_SUN, CARD_CRYSTALLIZE, CARD_DIPLOMACY, CARD_FIREBALL,
    CARD_IN_NEED, CARD_INTIMIDATE, CARD_MANA_DRAW, CARD_MARCH, CARD_PATH_FINDING, CARD_RAGE,
    CARD_STAMINA, CARD_SWIFTNESS, CARD_TEMPORAL_PORTAL, CARD_WOUND,
};
use mk_data::scenarios::{
    apply_action_upgrades_variant, blitz_conquest_2p, blitz_conquest_3p, solo_conquest,
    SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_BLITZ_CONQUEST_3P, SCENARIO_SOLO_CONQUEST,
};
use mk_data::units::{UNIT_CATAPULTS, UNIT_MAGIC_FAMILIARS, UNIT_SORCERERS};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::action_upgrades::compute_action_upgrade_scores_and_order;
use mk_engine::client_state::to_client_state;
use mk_engine::legal_actions::{
    enumerate_legal_actions_with_undo, immediate_blocking_pending_player_idx, interactive_player_id,
};
use mk_engine::setup::{create_multiplayer_game, create_solo_game_with_scenario};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    Hero, ManaColor, RoundPhase, SiteType, Terrain, TileId, TimeOfDay, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, UnitId, UnitInstanceId};
use mk_types::legal_action::{ActionUpgradesAction, LegalAction};
use mk_types::pending::{ActionUpgradesPhase, ActivePending};
use mk_types::state::{GameState, HexState, ManaToken, PlayerUnit, Site};

fn make_unit(instance_id: &str, unit_id: &str, level: u8, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn force_end_current_round(state: &mut GameState) {
    state.round_phase = RoundPhase::PlayerTurns;
    for player in &mut state.players {
        player.hand.clear();
        player.deck.clear();
    }
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    let undo = UndoStack::new();
    let mut undo_mut = undo;
    let active_idx = state
        .turn_order
        .iter()
        .position(|id| id == &state.turn_order[state.current_player_index as usize])
        .and_then(|pos| state.players.iter().position(|p| p.id == state.turn_order[pos]))
        .unwrap_or(0);
    let epoch = state.action_epoch;
    let _ = apply_legal_action(
        state,
        &mut undo_mut,
        active_idx,
        &LegalAction::ForfeitTurn,
        epoch,
    )
    .expect("ForfeitTurn should end round cleanly");
}

#[test]
fn night_only_non_final_trigger_and_early_end_guard() {
    let mut cfg = solo_conquest();
    apply_action_upgrades_variant(&mut cfg);
    let mut state =
        create_solo_game_with_scenario(42, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);

    // Round 1 (Day) end -> must NOT trigger Action Upgrades.
    assert_eq!(state.round, 1);
    assert_eq!(state.time_of_day, TimeOfDay::Day);
    force_end_current_round(&mut state);
    assert_eq!(state.round, 2);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert!(state.pending_action_upgrades.is_none());
    assert!(state.players[0].pending.active.is_none());

    // Round 2 (Night, non-final) end -> MUST trigger Action Upgrades.
    force_end_current_round(&mut state);
    assert_eq!(state.round, 3);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(state.pending_action_upgrades.is_some());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ActionUpgrades(_))
    ));

    // Skip to finish Action Upgrades and advance to Round 3 (Day).
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::Skip,
        },
        epoch,
    )
    .unwrap();
    assert!(state.pending_action_upgrades.is_none());

    // Round 3 (Day) end -> must NOT trigger Action Upgrades.
    force_end_current_round(&mut state);
    assert_eq!(state.round, 4);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert!(state.pending_action_upgrades.is_none());

    // Round 4 (Night, non-final in 6-round solo_conquest) end -> MUST trigger Action Upgrades.
    force_end_current_round(&mut state);
    assert_eq!(state.round, 5);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(state.pending_action_upgrades.is_some());
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::Skip,
        },
        epoch,
    )
    .unwrap();
    assert!(state.pending_action_upgrades.is_none());

    // Round 5 (Day) end -> must NOT trigger Action Upgrades.
    force_end_current_round(&mut state);
    assert_eq!(state.round, 6);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert!(state.pending_action_upgrades.is_none());

    // Round 6 (final Night) end -> game ends, must NOT trigger Action Upgrades.
    force_end_current_round(&mut state);
    assert!(state.game_ended);
    assert!(state.pending_action_upgrades.is_none());

    // Early end via scenario_end_triggered on a non-final Night -> must NOT trigger.
    let mut early_cfg = solo_conquest();
    apply_action_upgrades_variant(&mut early_cfg);
    let mut early =
        create_solo_game_with_scenario(99, Hero::Tovak, early_cfg, SCENARIO_SOLO_CONQUEST);
    early.round = 2;
    early.time_of_day = TimeOfDay::Night;
    early.scenario_end_triggered = true;
    early.final_turns_remaining = Some(1);
    force_end_current_round(&mut early);
    assert!(early.game_ended);
    assert!(early.pending_action_upgrades.is_none());
}

#[test]
fn pre_shuffle_zone_removal_magic_familiars_and_undo_from_select_throw_away() {
    // Place owned Action cards across hand, play_area, discard, deck, set-aside, and sparing power,
    // plus Wounds/Spells/Artifacts (which must NOT be throwable), with a Magic Familiars unit.
    let mut mp_cfg = blitz_conquest_2p();
    apply_action_upgrades_variant(&mut mp_cfg);
    let mut mp = create_multiplayer_game(
        13,
        &[Hero::Arythea, Hero::Tovak],
        mp_cfg,
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    mp.round = 2;
    mp.time_of_day = TimeOfDay::Night;
    mp.round_phase = RoundPhase::PlayerTurns;
    // Index 0 is consumed by main AA offer refresh before Action Upgrades reveals the next 3 cards.
    mp.decks.advanced_action_deck = vec![
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_INTIMIDATE),
        CardId::from(CARD_IN_NEED),
        CardId::from(CARD_PATH_FINDING),
    ];
    // Guarantee p0 picks first (lower score than p1).
    mp.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_WOUND)];
    mp.players[0].play_area = vec![CardId::from(CARD_MARCH)];
    mp.players[0].discard = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_FIREBALL)];
    mp.players[0].deck = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_AMULET_OF_THE_SUN)];
    mp.players[0].time_bending_set_aside_cards = vec![CardId::from(CARD_MANA_DRAW)];
    mp.players[0].tactic_state.sparing_power_stored = vec![CardId::from(CARD_CRYSTALLIZE)];
    mp.players[0].hand_limit = 5;
    let mut fam = make_unit("fam-mp", UNIT_MAGIC_FAMILIARS, 2, false);
    fam.mana_token = Some(ManaToken {
        color: ManaColor::Blue,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    mp.players[0].units.push(fam);
    // Give p1 higher score so p0 goes first; leave p1 with empty hand+deck to trigger round end.
    mp.players[1].hand.clear();
    mp.players[1].deck.clear();
    mp.players[1].units.push(make_unit("cat-1", UNIT_CATAPULTS, 3, false));
    mp.players[1].units.push(make_unit("sor-1", UNIT_SORCERERS, 3, false));
    mp.players[1].units.push(make_unit("sor-2", UNIT_SORCERERS, 3, false));
    mp.end_of_round_announced_by = Some(mp.players[0].id.clone());
    mp.current_player_index = 1;

    let mut undo = UndoStack::new();
    let epoch = mp.action_epoch;
    apply_legal_action(&mut mp, &mut undo, 1, &LegalAction::ForfeitTurn, epoch).unwrap();

    // Action Upgrades active for p0, while p1 waits.
    assert_eq!(mp.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(immediate_blocking_pending_player_idx(&mp), Some(0));
    assert_eq!(interactive_player_id(&mp), Some(&mp.players[0].id));
    assert!(
        enumerate_legal_actions_with_undo(&mp, 1, &undo)
            .actions
            .is_empty()
    );

    // Privacy: p1 sees table state (displayed AAs, scores) but NOT p0's throwable cards.
    let p0_view = to_client_state(&mp, &mp.players[0].id);
    let p1_view = to_client_state(&mp, &mp.players[1].id);
    assert!(p0_view.action_upgrades.is_some());
    assert!(p1_view.action_upgrades.is_some());
    assert!(
        p0_view.players[0]
            .pending
            .as_ref()
            .unwrap()
            .action_upgrades_data
            .is_some()
    );
    assert!(
        p1_view.players[0]
            .pending
            .as_ref()
            .unwrap()
            .action_upgrades_data
            .is_none()
    );

    let throwable = match mp.players[0].pending.active.as_ref().unwrap() {
        ActivePending::ActionUpgrades(p) => p.throwable_cards.clone(),
        other => panic!("expected ActionUpgrades pending, got {other:?}"),
    };
    let mut expected_sorted = vec![
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_MANA_DRAW),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_SWIFTNESS),
    ];
    expected_sorted.sort();
    assert_eq!(throwable, expected_sorted);
    assert!(!throwable.iter().any(|c| c.as_str() == CARD_WOUND));
    assert!(!throwable.iter().any(|c| c.as_str() == CARD_FIREBALL));
    assert!(!throwable.iter().any(|c| c.as_str() == CARD_AMULET_OF_THE_SUN));

    // Step 1: Pick Intimidate (aa_index 0, Red Combat) -> enters SelectThrowAwayCard with Undo available.
    let epoch = mp.action_epoch;
    apply_checked_action(
        &mut mp,
        &mut undo,
        0,
        &LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::PickAdvancedAction { aa_index: 0 },
        },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        mp.players[0].pending.active,
        Some(ActivePending::ActionUpgrades(ref p)) if p.phase == ActionUpgradesPhase::SelectThrowAwayCard
    ));
    let throw_actions = enumerate_legal_actions_with_undo(&mp, 0, &undo).actions;
    assert!(throw_actions.contains(&LegalAction::Undo));

    // Undo returns cleanly to SelectNewAa.
    let epoch = mp.action_epoch;
    apply_checked_action(&mut mp, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(matches!(
        mp.players[0].pending.active,
        Some(ActivePending::ActionUpgrades(ref p)) if p.phase == ActionUpgradesPhase::SelectNewAa
    ));
    assert!(mp.players[0].removed_cards.is_empty());

    // Re-pick Intimidate and throw away Swiftness (lives in deck!).
    let epoch = mp.action_epoch;
    apply_checked_action(
        &mut mp,
        &mut undo,
        0,
        &LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::PickAdvancedAction { aa_index: 0 },
        },
        epoch,
    )
    .unwrap();
    let swiftness_idx = throwable
        .iter()
        .position(|c| c.as_str() == CARD_SWIFTNESS)
        .unwrap();
    let epoch = mp.action_epoch;
    let res = apply_checked_action(
        &mut mp,
        &mut undo,
        0,
        &LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::ThrowAwayCard {
                card_index: swiftness_idx,
            },
        },
        epoch,
    )
    .unwrap();
    assert!(!undo.can_undo(), "ThrowAwayCard must checkpoint undo");
    assert!(res.events.iter().any(|ev| matches!(
        ev,
        GameEvent::CardGained { player_id, card_id }
            if player_id == &mp.players[0].id && card_id.as_str() == CARD_INTIMIDATE
    )));
    assert_eq!(mp.players[0].removed_cards, vec![CardId::from(CARD_SWIFTNESS)]);

    // Now p1 picks -> Skip to complete Action Upgrades and trigger deferred round reset.
    assert_eq!(immediate_blocking_pending_player_idx(&mp), Some(1));
    let epoch = mp.action_epoch;
    apply_checked_action(
        &mut mp,
        &mut undo,
        1,
        &LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::Skip,
        },
        epoch,
    )
    .unwrap();
    assert!(mp.pending_action_upgrades.is_none());

    // p0's gained Intimidate was shuffled into hand+deck and full hand_limit (5) was drawn.
    let p0_all: Vec<&str> = mp.players[0]
        .hand
        .iter()
        .chain(mp.players[0].deck.iter())
        .map(CardId::as_str)
        .collect();
    assert!(p0_all.contains(&CARD_INTIMIDATE));
    assert!(!p0_all.contains(&CARD_SWIFTNESS));
    assert_eq!(mp.players[0].hand.len(), 5);

    // Magic Familiars installed UnitMaintenance, which MUST NOT block TacticsSelection.
    assert!(matches!(
        mp.players[0].pending.active,
        Some(ActivePending::UnitMaintenance(_))
    ));
    assert_eq!(immediate_blocking_pending_player_idx(&mp), None);
    let selector_idx = mp
        .players
        .iter()
        .position(|p| Some(&p.id) == mp.current_tactic_selector.as_ref())
        .unwrap();
    assert!(
        enumerate_legal_actions_with_undo(&mp, selector_idx, &undo)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::SelectTactic { .. }))
    );
}

#[test]
fn scoring_formula_wounded_units_level_offset_and_double_tiebreaker() {
    let mut cfg = blitz_conquest_3p();
    apply_action_upgrades_variant(&mut cfg);
    let mut state = create_multiplayer_game(
        19,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_BLITZ_CONQUEST_3P,
    );

    // Clear starting cards/crystals/units for exact score math.
    for p in &mut state.players {
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
        p.attached_banners.clear();
        p.units.clear();
        p.crystals = Default::default();
        p.level = 1;
        p.fame = 0;
    }

    // player_0: Level 3 -> 1 Artifact (2) + 1 Spell (2) + 2 AAs (2) + 3 crystals (1)
    // + healthy L3 unit (3) + wounded L3 unit (1) = base 11 + level bonus +6 = 17.
    let p0 = &mut state.players[0];
    p0.level = 3;
    p0.hand = vec![
        CardId::from(CARD_AMULET_OF_THE_SUN),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_INTIMIDATE),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_WOUND),
    ];
    p0.crystals.red = 2;
    p0.crystals.blue = 1;
    p0.units.push(make_unit("u-healthy", UNIT_CATAPULTS, 3, false));
    p0.units.push(make_unit("u-wounded", UNIT_SORCERERS, 3, true));

    // player_1 and player_2 tie on score 5 and Fame 10, turn_order = [p1, p2, p0].
    let p1_id = state.players[1].id.clone();
    let p2_id = state.players[2].id.clone();
    let p0_id = state.players[0].id.clone();
    state.players[1].fame = 10;
    state.players[1].hand = vec![
        CardId::from(CARD_AMULET_OF_THE_SUN),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_INTIMIDATE),
        CardId::from(CARD_WOUND),
    ];
    state.players[2].fame = 10;
    state.players[2].hand = vec![
        CardId::from(CARD_AMULET_OF_THE_SUN),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_WOUND),
    ];
    state.turn_order = vec![p1_id.clone(), p2_id.clone(), p0_id.clone()];

    let (scores, pick_order) = compute_action_upgrade_scores_and_order(&state);
    assert_eq!(pick_order, vec![p2_id.clone(), p1_id.clone(), p0_id.clone()]);
    let s0 = scores.iter().find(|s| s.player_id == p0_id).unwrap();
    assert_eq!(s0.level_bonus, 6);
    assert_eq!(s0.score, 17);
    let s1 = scores.iter().find(|s| s.player_id == p1_id).unwrap();
    let s2 = scores.iter().find(|s| s.player_id == p2_id).unwrap();
    assert_eq!(s1.score, 5);
    assert_eq!(s2.score, 5);
}

#[test]
fn aa_shortage_starves_monastery_first_and_skips_when_zero_remain() {
    // Case A: 3p game (players + 1 = 4), 1 unburned Monastery, main offer missing 1 slot,
    // 3 total cards left after returns -> main offer refills to 3 FIRST, Action Upgrades gets 2,
    // Monastery gets 0, and unpicked Action Upgrade cards return to deck bottom.
    let mut cfg = blitz_conquest_3p();
    apply_action_upgrades_variant(&mut cfg);
    let mut state = create_multiplayer_game(
        31,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_BLITZ_CONQUEST_3P,
    );
    state.round = 2;
    state.time_of_day = TimeOfDay::Night;
    state.round_phase = RoundPhase::PlayerTurns;
    state.map.hexes.insert(
        "3,0".to_string(),
        HexState {
            coord: HexCoord::new(3, 0),
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside5,
            site: Some(Site {
                site_type: SiteType::Monastery,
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
            shield_tokens: Vec::new(),
        },
    );
    state.offers.advanced_actions = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_DIPLOMACY)];
    state.decks.advanced_action_deck =
        vec![CardId::from(CARD_INTIMIDATE), CardId::from(CARD_IN_NEED)];

    for p in &mut state.players {
        p.hand.clear();
        p.deck.clear();
    }
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    let mut undo = UndoStack::new();
    let cur_idx = state.current_player_index as usize;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, cur_idx, &LegalAction::ForfeitTurn, epoch).unwrap();

    // Main AA offer topped up to 3 FIRST.
    assert_eq!(state.offers.advanced_actions.len(), 3);
    // Monastery starved first (still empty while Action Upgrades is open).
    assert!(state.offers.monastery_advanced_actions.is_empty());
    // Action Upgrades received the remaining 2 cards (NOT 4).
    let displayed = state
        .pending_action_upgrades
        .as_ref()
        .unwrap()
        .displayed_aas
        .clone();
    assert_eq!(displayed.len(), 2);
    assert!(state.decks.advanced_action_deck.is_empty());

    // All 3 players skip -> unpicked cards return to bottom of AA deck, then Monastery draws 1st!
    for _ in 0..3 {
        let idx = immediate_blocking_pending_player_idx(&state).unwrap();
        let epoch = state.action_epoch;
        apply_checked_action(
            &mut state,
            &mut undo,
            idx,
            &LegalAction::ResolveActionUpgrades {
                action: ActionUpgradesAction::Skip,
            },
            epoch,
        )
        .unwrap();
    }
    assert!(state.pending_action_upgrades.is_none());
    // First returned unpicked card went to Monastery; second remains in AA deck.
    assert_eq!(state.offers.monastery_advanced_actions, vec![displayed[0].clone()]);
    assert_eq!(state.decks.advanced_action_deck, vec![displayed[1].clone()]);

    // Case B: 0 cards left for Action Upgrades after main AA offer top-up -> skips cleanly!
    let mut zero_cfg = blitz_conquest_3p();
    apply_action_upgrades_variant(&mut zero_cfg);
    let mut zero = create_multiplayer_game(
        37,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        zero_cfg,
        SCENARIO_BLITZ_CONQUEST_3P,
    );
    zero.round = 2;
    zero.time_of_day = TimeOfDay::Night;
    zero.round_phase = RoundPhase::PlayerTurns;
    zero.offers.advanced_actions = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    zero.offers.monastery_advanced_actions = vec![CardId::from(CARD_TEMPORAL_PORTAL)];
    zero.decks.advanced_action_deck.clear();
    for p in &mut zero.players {
        p.hand.clear();
        p.deck.clear();
    }
    zero.end_of_round_announced_by = Some(zero.players[0].id.clone());
    let mut undo_zero = UndoStack::new();
    let cur_idx = zero.current_player_index as usize;
    let epoch = zero.action_epoch;
    apply_legal_action(&mut zero, &mut undo_zero, cur_idx, &LegalAction::ForfeitTurn, epoch)
        .unwrap();
    assert_eq!(zero.round_phase, RoundPhase::TacticsSelection);
    assert!(zero.pending_action_upgrades.is_none());
    assert_eq!(
        zero.offers.advanced_actions,
        vec![
            CardId::from(CARD_TEMPORAL_PORTAL),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
        ]
    );
    assert!(zero.offers.monastery_advanced_actions.is_empty());

    // Case C: Non-empty AA deck remaining after Action Upgrades reveal -> Monastery draws the
    // earlier remaining card, and unpicked displayed AAs land at the bottom behind remaining cards.
    let mut non_empty_cfg = blitz_conquest_2p();
    apply_action_upgrades_variant(&mut non_empty_cfg);
    let mut non_empty = create_multiplayer_game(
        41,
        &[Hero::Arythea, Hero::Tovak],
        non_empty_cfg,
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    non_empty.round = 2;
    non_empty.time_of_day = TimeOfDay::Night;
    non_empty.round_phase = RoundPhase::PlayerTurns;
    non_empty.map.hexes.insert(
        "3,0".to_string(),
        HexState {
            coord: HexCoord::new(3, 0),
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside5,
            site: Some(Site {
                site_type: SiteType::Monastery,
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
            shield_tokens: Vec::new(),
        },
    );
    non_empty.offers.advanced_actions = vec![
        CardId::from(CARD_RAGE),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
    ];
    non_empty.offers.monastery_advanced_actions.clear();
    // Index 0 refills main offer after rotation; indices 1..=3 become Action Upgrades displayed_aas;
    // indices 4..=5 remain in the deck (4 drawn by Monastery, 5 stays above returned displayed_aas).
    non_empty.decks.advanced_action_deck = vec![
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_INTIMIDATE),
        CardId::from(CARD_IN_NEED),
        CardId::from(CARD_PATH_FINDING),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_TEMPORAL_PORTAL),
    ];
    for p in &mut non_empty.players {
        p.hand.clear();
        p.deck.clear();
    }
    non_empty.end_of_round_announced_by = Some(non_empty.players[0].id.clone());
    let mut undo_ne = UndoStack::new();
    let cur_idx = non_empty.current_player_index as usize;
    let epoch = non_empty.action_epoch;
    apply_legal_action(&mut non_empty, &mut undo_ne, cur_idx, &LegalAction::ForfeitTurn, epoch)
        .unwrap();

    let displayed_ne = non_empty
        .pending_action_upgrades
        .as_ref()
        .unwrap()
        .displayed_aas
        .clone();
    assert_eq!(displayed_ne.len(), 3);
    assert_eq!(
        non_empty.decks.advanced_action_deck,
        vec![
            CardId::from(CARD_DIPLOMACY),
            CardId::from(CARD_TEMPORAL_PORTAL),
            CardId::from(CARD_STAMINA),
        ]
    );
    for _ in 0..2 {
        let idx = immediate_blocking_pending_player_idx(&non_empty).unwrap();
        let epoch = non_empty.action_epoch;
        apply_checked_action(
            &mut non_empty,
            &mut undo_ne,
            idx,
            &LegalAction::ResolveActionUpgrades {
                action: ActionUpgradesAction::Skip,
            },
            epoch,
        )
        .unwrap();
    }
    assert!(non_empty.pending_action_upgrades.is_none());
    // Monastery drew the earlier card from deck top (Diplomacy), NOT an unpicked upgrade card.
    assert_eq!(
        non_empty.offers.monastery_advanced_actions,
        vec![CardId::from(CARD_DIPLOMACY)]
    );
    // Unpicked displayed_aas landed at the bottom behind the remaining deck cards.
    let mut expected_deck = vec![
        CardId::from(CARD_TEMPORAL_PORTAL),
        CardId::from(CARD_STAMINA),
    ];
    expected_deck.extend(displayed_ne);
    assert_eq!(non_empty.decks.advanced_action_deck, expected_deck);
}

#[test]
fn disabled_action_upgrades_preserves_normal_night_transition() {
    let cfg = solo_conquest();
    assert!(!cfg.action_upgrades_enabled);
    let mut state = create_solo_game_with_scenario(55, Hero::Norowas, cfg, SCENARIO_SOLO_CONQUEST);
    state.round = 2;
    state.time_of_day = TimeOfDay::Night;
    force_end_current_round(&mut state);
    assert_eq!(state.round, 3);
    assert!(state.pending_action_upgrades.is_none());
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
}
