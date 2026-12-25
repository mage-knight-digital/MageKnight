//! End-to-end engine integration tests for Braevalar's Druidic Paths (#753).
//!
//! Every test drives state transitions exclusively through the public checked action
//! pipeline (`apply_checked_action`, `enumerate_legal_actions_with_undo`, `to_client_state`,
//! and `evaluate_move_entry`) without mutating modifiers or invoking internal turn-end
//! helpers directly.

use mk_data::{
    cards::{
        CARD_BRAEVALAR_DRUIDIC_PATHS, CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_MARCH, CARD_MIST_FORM,
        CARD_SONG_OF_WIND, CARD_STAMINA,
    },
    scenarios::{
        full_conquest_2p, solo_conquest, SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST,
    },
    tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START},
};
use mk_engine::{
    action_pipeline::apply_checked_action,
    client_state::{
        to_client_state, PENDING_PHASE_HEX_COST_REDUCTION, PENDING_PHASE_TERRAIN_COST_REDUCTION,
    },
    legal_actions::enumerate_legal_actions_with_undo,
    movement::{evaluate_move_entry, MoveBlockReason},
    setup::{create_multiplayer_game, create_solo_game, create_solo_game_with_scenario},
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, Hero, ManaColor, RoundPhase, Terrain, TileId, TimeOfDay},
    hex::HexCoord,
    ids::{CardId, TacticId},
    legal_action::LegalAction,
    modifier::ModifierSource,
    pending::{ActivePending, TerrainCostReductionMode},
    scoring::ExpansionId,
    state::{GameState, HexState, ManaToken, ManaTokenSource},
};

const KIND_TERRAIN_COST_REDUCTION: &str = "terrain_cost_reduction";

fn insert_hex(state: &mut GameState, coord: HexCoord, terrain: Terrain) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn replace_map_hexes(state: &mut GameState, hexes: &[(HexCoord, Terrain)]) {
    state.map.hexes.clear();
    for &(coord, terrain) in hexes {
        insert_hex(state, coord, terrain);
    }
}

fn give_blue_mana(state: &mut GameState, player_idx: usize, count: usize) {
    for _ in 0..count {
        state.players[player_idx].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }
}

fn apply_checked(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch_before = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch_before)
        .unwrap_or_else(|err| panic!("expected checked action {action:?} to succeed: {err:?}"));
    assert!(
        state.action_epoch > epoch_before,
        "action_epoch must advance after {action:?}"
    );
}

fn find_play_basic(
    state: &GameState,
    undo: &UndoStack,
    player_idx: usize,
    target_card_id: &str,
) -> LegalAction {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    legal
        .actions
        .into_iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == target_card_id
            )
        })
        .unwrap_or_else(|| panic!("expected PlayCardBasic for {target_card_id} to be legal"))
}

fn find_play_powered(
    state: &GameState,
    undo: &UndoStack,
    player_idx: usize,
    target_card_id: &str,
    expected_color: Option<BasicManaColor>,
) -> LegalAction {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    legal
        .actions
        .into_iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::PlayCardPowered {
                    card_id,
                    mana_color,
                    ..
                } if card_id.as_str() == target_card_id && *mana_color == expected_color
            )
        })
        .unwrap_or_else(|| {
            panic!("expected PlayCardPowered({expected_color:?}) for {target_card_id} to be legal")
        })
}

fn legal_move_costs(
    state: &GameState,
    undo: &UndoStack,
    player_idx: usize,
    target_coord: HexCoord,
) -> Vec<u32> {
    enumerate_legal_actions_with_undo(state, player_idx, undo)
        .actions
        .into_iter()
        .filter_map(|action| match action {
            LegalAction::Move { target, cost } if target == target_coord => Some(cost),
            _ => None,
        })
        .collect()
}

fn assert_legal_move_cost(
    state: &GameState,
    undo: &UndoStack,
    player_idx: usize,
    target: HexCoord,
    expected_cost: u32,
) {
    assert_eq!(
        legal_move_costs(state, undo, player_idx, target),
        vec![expected_cost],
        "expected exactly one LegalAction::Move to {target:?} at cost {expected_cost}"
    );
}

fn assert_no_legal_move(
    state: &GameState,
    undo: &UndoStack,
    player_idx: usize,
    target: HexCoord,
) {
    assert!(
        legal_move_costs(state, undo, player_idx, target).is_empty(),
        "expected no LegalAction::Move to {target:?}"
    );
}

fn assert_impassable(state: &GameState, undo: &UndoStack, player_idx: usize, target: HexCoord) {
    let entry = evaluate_move_entry(state, player_idx, target);
    assert_eq!(
        entry.cost, None,
        "expected impassable hex {target:?} to have no move cost"
    );
    assert_eq!(
        entry.block_reason,
        Some(MoveBlockReason::Impassable),
        "expected hex {target:?} to be blocked as Impassable"
    );
    assert_no_legal_move(state, undo, player_idx, target);
}

fn setup_solo_braevalar_in_turns(
    time_of_day: TimeOfDay,
    hand: &[&str],
    hexes: &[(HexCoord, Terrain)],
) -> (GameState, UndoStack) {
    let mut cfg = solo_conquest();
    cfg.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    let mut state =
        create_solo_game_with_scenario(42, Hero::Braevalar, cfg, SCENARIO_SOLO_CONQUEST);
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    state.time_of_day = time_of_day;
    state.source.dice.clear();
    state.players[0].hand = hand.iter().map(|&id| CardId::from(id)).collect();
    state.players[0].position = Some(HexCoord::new(0, 0));
    replace_map_hexes(&mut state, hexes);
    (state, undo)
}

fn play_druidic_paths_basic_and_resolve(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    target_hex: HexCoord,
) {
    let play = find_play_basic(state, undo, player_idx, CARD_BRAEVALAR_DRUIDIC_PATHS);
    apply_checked(state, undo, player_idx, &play);
    let resolve = LegalAction::ResolveHexCostReduction {
        coordinate: target_hex,
    };
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(&resolve),
        "expected {resolve:?} to be legal"
    );
    apply_checked(state, undo, player_idx, &resolve);
}

fn play_druidic_paths_powered_and_resolve(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    target_terrain: Terrain,
) {
    let play = find_play_powered(
        state,
        undo,
        player_idx,
        CARD_BRAEVALAR_DRUIDIC_PATHS,
        Some(BasicManaColor::Blue),
    );
    apply_checked(state, undo, player_idx, &play);
    let resolve = LegalAction::ResolveTerrainCostReduction {
        terrain: target_terrain,
    };
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(&resolve),
        "expected {resolve:?} to be legal"
    );
    apply_checked(state, undo, player_idx, &resolve);
}

#[test]
fn braevalar_real_solo_deck_pre_move_and_druidic_paths_basic_flow() {
    // Verify real solo setup deck contains Braevalar's Druidic Paths replacement.
    let solo_state = create_solo_game(42, Hero::Braevalar);
    let full_deck: Vec<&str> = solo_state.players[0]
        .hand
        .iter()
        .chain(solo_state.players[0].deck.iter())
        .map(CardId::as_str)
        .collect();
    assert_eq!(full_deck.len(), 16);
    assert_eq!(
        full_deck
            .iter()
            .filter(|&&id| id == CARD_BRAEVALAR_DRUIDIC_PATHS)
            .count(),
        1
    );
    assert_eq!(
        full_deck
            .iter()
            .filter(|&&id| id == CARD_BRAEVALAR_ONE_WITH_THE_LAND)
            .count(),
        1
    );
    assert_eq!(full_deck.iter().filter(|&&id| id == CARD_MARCH).count(), 1);
    assert_eq!(
        full_deck.iter().filter(|&&id| id == CARD_STAMINA).count(),
        1
    );

    let origin = HexCoord::new(0, 0);
    let step_plains = HexCoord::new(1, 0);
    let target_forest = HexCoord::new(2, 0);
    let other_forest = HexCoord::new(1, -1);

    let mut state = solo_state;
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
    ];
    state.players[0].position = Some(origin);
    replace_map_hexes(
        &mut state,
        &[
            (origin, Terrain::Plains),
            (step_plains, Terrain::Plains),
            (target_forest, Terrain::Forest),
            (other_forest, Terrain::Forest),
        ],
    );

    // Pre-move via March onto adjacent Plains hex (1, 0).
    let play_march = find_play_basic(&state, &undo, 0, CARD_MARCH);
    apply_checked(&mut state, &mut undo, 0, &play_march);
    assert_eq!(state.players[0].move_points, 2);
    assert_legal_move_cost(&state, &undo, 0, step_plains, 2);
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: step_plains,
            cost: 2,
        },
    );
    assert_eq!(state.players[0].position, Some(step_plains));
    assert_eq!(state.players[0].move_points, 0);

    // Play Druidic Paths basic from the new position.
    let play_druidic = find_play_basic(&state, &undo, 0, CARD_BRAEVALAR_DRUIDIC_PATHS);
    apply_checked(&mut state, &mut undo, 0, &play_druidic);
    assert_eq!(state.players[0].move_points, 2);
    assert!(
        matches!(
            &state.players[0].pending.active,
            Some(ActivePending::TerrainCostReduction(tcr))
                if tcr.mode == TerrainCostReductionMode::Hex
                    && tcr.reduction == -1
                    && tcr.minimum_cost == 2
        ),
        "expected Hex TerrainCostReduction pending, got {:?}",
        state.players[0].pending.active
    );

    let pid = state.players[0].id.clone();
    let client = to_client_state(&state, &pid);
    let pending = client.players[0]
        .pending
        .as_ref()
        .expect("client state must expose TerrainCostReduction pending");
    assert_eq!(pending.kind, KIND_TERRAIN_COST_REDUCTION);
    assert_eq!(
        pending.phase.as_deref(),
        Some(PENDING_PHASE_HEX_COST_REDUCTION)
    );

    let legal_while_pending = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_while_pending
        .actions
        .contains(&LegalAction::ResolveHexCostReduction {
            coordinate: target_forest,
        }));
    assert!(
        !legal_while_pending
            .actions
            .iter()
            .any(|action| matches!(action, LegalAction::Move { .. })),
        "Move must not be legal while TerrainCostReduction is pending"
    );

    // Resolve Hex cost reduction on target_forest only.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_forest,
        },
    );
    assert!(state.players[0].pending.active.is_none());
    assert!(to_client_state(&state, &pid).players[0].pending.is_none());

    assert_eq!(evaluate_move_entry(&state, 0, target_forest).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, other_forest).cost, Some(3));
    assert_legal_move_cost(&state, &undo, 0, target_forest, 2);
    assert_no_legal_move(&state, &undo, 0, other_forest);

    // Execute Move onto target_forest and confirm move points consumed.
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: target_forest,
            cost: 2,
        },
    );
    assert_eq!(state.players[0].position, Some(target_forest));
    assert_eq!(state.players[0].move_points, 0);
}

#[test]
fn druidic_paths_powered_multi_hex_day_forest_and_night_plains() {
    // Part 1: Day Forest -> 2 consecutive Forest hexes (2 + 2 = 4 move total).
    let origin = HexCoord::new(0, 0);
    let forest_1 = HexCoord::new(1, 0);
    let forest_2 = HexCoord::new(2, 0);
    let hills = HexCoord::new(1, -1);
    let swamp = HexCoord::new(0, 1);

    let (mut state, mut undo) = setup_solo_braevalar_in_turns(
        TimeOfDay::Day,
        &[CARD_BRAEVALAR_DRUIDIC_PATHS],
        &[
            (origin, Terrain::Plains),
            (forest_1, Terrain::Forest),
            (forest_2, Terrain::Forest),
            (hills, Terrain::Hills),
            (swamp, Terrain::Swamp),
        ],
    );
    give_blue_mana(&mut state, 0, 1);

    let play_powered = find_play_powered(
        &state,
        &undo,
        0,
        CARD_BRAEVALAR_DRUIDIC_PATHS,
        Some(BasicManaColor::Blue),
    );
    apply_checked(&mut state, &mut undo, 0, &play_powered);
    assert_eq!(state.players[0].move_points, 4);

    let pid = state.players[0].id.clone();
    let client = to_client_state(&state, &pid);
    let pending = client.players[0]
        .pending
        .as_ref()
        .expect("powered Druidic Paths must set client pending");
    assert_eq!(pending.kind, KIND_TERRAIN_COST_REDUCTION);
    assert_eq!(
        pending.phase.as_deref(),
        Some(PENDING_PHASE_TERRAIN_COST_REDUCTION)
    );
    let legal_pending = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_pending
        .actions
        .contains(&LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Forest,
        }));
    assert!(!legal_pending
        .actions
        .iter()
        .any(|action| matches!(action, LegalAction::Move { .. })));

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Forest,
        },
    );
    assert!(state.players[0].pending.active.is_none());
    assert!(to_client_state(&state, &pid).players[0].pending.is_none());
    assert_eq!(evaluate_move_entry(&state, 0, forest_1).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, forest_2).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, hills).cost, Some(3));
    assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(5));

    assert_legal_move_cost(&state, &undo, 0, forest_1, 2);
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: forest_1,
            cost: 2,
        },
    );
    assert_eq!(state.players[0].position, Some(forest_1));
    assert_eq!(state.players[0].move_points, 2);

    assert_legal_move_cost(&state, &undo, 0, forest_2, 2);
    assert_no_legal_move(&state, &undo, 0, hills);
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: forest_2,
            cost: 2,
        },
    );
    assert_eq!(state.players[0].position, Some(forest_2));
    assert_eq!(state.players[0].move_points, 0);

    // Part 2: Night Plains -> 3 reduced to 2 across 2 consecutive Plains hexes (2 + 2 = 4).
    let plains_1 = HexCoord::new(1, 0);
    let plains_2 = HexCoord::new(2, 0);
    let night_forest = HexCoord::new(0, 1);

    let (mut night_state, mut night_undo) = setup_solo_braevalar_in_turns(
        TimeOfDay::Night,
        &[CARD_BRAEVALAR_DRUIDIC_PATHS],
        &[
            (origin, Terrain::Plains),
            (plains_1, Terrain::Plains),
            (plains_2, Terrain::Plains),
            (night_forest, Terrain::Forest),
        ],
    );
    give_blue_mana(&mut night_state, 0, 1);
    assert_eq!(evaluate_move_entry(&night_state, 0, plains_1).cost, Some(3));
    assert_eq!(
        evaluate_move_entry(&night_state, 0, night_forest).cost,
        Some(5)
    );

    let play_night = find_play_powered(
        &night_state,
        &night_undo,
        0,
        CARD_BRAEVALAR_DRUIDIC_PATHS,
        Some(BasicManaColor::Blue),
    );
    apply_checked(&mut night_state, &mut night_undo, 0, &play_night);
    let night_pid = night_state.players[0].id.clone();
    assert_eq!(
        to_client_state(&night_state, &night_pid).players[0]
            .pending
            .as_ref()
            .and_then(|p| p.phase.as_deref()),
        Some(PENDING_PHASE_TERRAIN_COST_REDUCTION)
    );
    apply_checked(
        &mut night_state,
        &mut night_undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Plains,
        },
    );
    assert_eq!(evaluate_move_entry(&night_state, 0, plains_1).cost, Some(2));
    assert_eq!(evaluate_move_entry(&night_state, 0, plains_2).cost, Some(2));
    assert_eq!(
        evaluate_move_entry(&night_state, 0, night_forest).cost,
        Some(5)
    );

    assert_legal_move_cost(&night_state, &night_undo, 0, plains_1, 2);
    apply_checked(
        &mut night_state,
        &mut night_undo,
        0,
        &LegalAction::Move {
            target: plains_1,
            cost: 2,
        },
    );
    assert_eq!(night_state.players[0].position, Some(plains_1));
    assert_eq!(night_state.players[0].move_points, 2);

    assert_legal_move_cost(&night_state, &night_undo, 0, plains_2, 2);
    apply_checked(
        &mut night_state,
        &mut night_undo,
        0,
        &LegalAction::Move {
            target: plains_2,
            cost: 2,
        },
    );
    assert_eq!(night_state.players[0].position, Some(plains_2));
    assert_eq!(night_state.players[0].move_points, 0);
}

#[test]
fn mist_form_basic_and_druidic_paths_basic_hex_mode_both_play_orders() {
    let origin = HexCoord::new(0, 0);
    let swamp = HexCoord::new(1, 0);
    let lake = HexCoord::new(0, 1);
    let hills = HexCoord::new(-1, 0);
    let mountain = HexCoord::new(0, -1);
    let hexes = [
        (origin, Terrain::Plains),
        (swamp, Terrain::Swamp),
        (lake, Terrain::Lake),
        (hills, Terrain::Hills),
        (mountain, Terrain::Mountain),
    ];

    for mist_first in [true, false] {
        // Target Swamp, Hills, and Mountain in both play orders.
        for target_hex in [swamp, hills, mountain] {
            let (mut state, mut undo) = setup_solo_braevalar_in_turns(
                TimeOfDay::Day,
                &[CARD_MIST_FORM, CARD_BRAEVALAR_DRUIDIC_PATHS],
                &hexes,
            );
            give_blue_mana(&mut state, 0, 1);

            if mist_first {
                let mist = find_play_basic(&state, &undo, 0, CARD_MIST_FORM);
                apply_checked(&mut state, &mut undo, 0, &mist);
                play_druidic_paths_basic_and_resolve(&mut state, &mut undo, 0, target_hex);
            } else {
                play_druidic_paths_basic_and_resolve(&mut state, &mut undo, 0, target_hex);
                let mist = find_play_basic(&state, &undo, 0, CARD_MIST_FORM);
                apply_checked(&mut state, &mut undo, 0, &mist);
            }

            assert_eq!(
                state.players[0].move_points, 6,
                "Mist Form (4) + Druidic Paths basic (2) should grant 6 move points"
            );

            // Swamp is clamped at minimum_cost 2 (never 1).
            assert_eq!(
                evaluate_move_entry(&state, 0, swamp).cost,
                Some(2),
                "Swamp must stay at cost 2 (mist_first={mist_first}, target={target_hex:?})"
            );
            assert_legal_move_cost(&state, &undo, 0, swamp, 2);

            // Lake stays passable at cost 2 via Mist Form.
            assert_eq!(evaluate_move_entry(&state, 0, lake).cost, Some(2));
            assert_legal_move_cost(&state, &undo, 0, lake, 2);

            // Hills and Mountain remain Impassable even if directly targeted by Druidic Paths.
            assert_impassable(&state, &undo, 0, hills);
            assert_impassable(&state, &undo, 0, mountain);

            // Executing Move onto Swamp (or Lake) consumes exactly 2 move points.
            let destination = if target_hex == swamp { swamp } else { lake };
            apply_checked(
                &mut state,
                &mut undo,
                0,
                &LegalAction::Move {
                    target: destination,
                    cost: 2,
                },
            );
            assert_eq!(state.players[0].position, Some(destination));
            assert_eq!(state.players[0].move_points, 4);
        }
    }
}

#[test]
fn mist_form_basic_and_druidic_paths_powered_terrain_mode_both_play_orders() {
    let origin = HexCoord::new(0, 0);
    let swamp = HexCoord::new(1, 0);
    let lake = HexCoord::new(0, 1);
    let hills = HexCoord::new(-1, 0);
    let mountain = HexCoord::new(0, -1);
    let hexes = [
        (origin, Terrain::Plains),
        (swamp, Terrain::Swamp),
        (lake, Terrain::Lake),
        (hills, Terrain::Hills),
        (mountain, Terrain::Mountain),
    ];

    for mist_first in [true, false] {
        for selected_terrain in [Terrain::Swamp, Terrain::Hills] {
            let (mut state, mut undo) = setup_solo_braevalar_in_turns(
                TimeOfDay::Day,
                &[CARD_MIST_FORM, CARD_BRAEVALAR_DRUIDIC_PATHS],
                &hexes,
            );
            // 1 Blue mana for Mist Form basic + 1 Blue mana for Druidic Paths powered.
            give_blue_mana(&mut state, 0, 2);

            if mist_first {
                let mist = find_play_basic(&state, &undo, 0, CARD_MIST_FORM);
                apply_checked(&mut state, &mut undo, 0, &mist);
                play_druidic_paths_powered_and_resolve(&mut state, &mut undo, 0, selected_terrain);
            } else {
                play_druidic_paths_powered_and_resolve(&mut state, &mut undo, 0, selected_terrain);
                let mist = find_play_basic(&state, &undo, 0, CARD_MIST_FORM);
                apply_checked(&mut state, &mut undo, 0, &mist);
            }

            assert_eq!(state.players[0].move_points, 8);
            assert_eq!(
                evaluate_move_entry(&state, 0, swamp).cost,
                Some(2),
                "Swamp must be clamped at 2, never 1 (mist_first={mist_first}, terrain={selected_terrain:?})"
            );
            assert_legal_move_cost(&state, &undo, 0, swamp, 2);
            assert_eq!(evaluate_move_entry(&state, 0, lake).cost, Some(2));
            assert_legal_move_cost(&state, &undo, 0, lake, 2);

            // Hills and Mountain stay Impassable even when Terrain::Hills was chosen.
            assert_impassable(&state, &undo, 0, hills);
            assert_impassable(&state, &undo, 0, mountain);

            apply_checked(
                &mut state,
                &mut undo,
                0,
                &LegalAction::Move {
                    target: swamp,
                    cost: 2,
                },
            );
            assert_eq!(state.players[0].position, Some(swamp));
            assert_eq!(state.players[0].move_points, 6);
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum StackCard {
    MistForm,
    DruidicPaths,
    SongOfWind,
}

#[test]
fn three_way_order_invariant_stacking_mist_form_druidic_paths_song_of_wind_desert() {
    let origin = HexCoord::new(0, 0);
    let desert = HexCoord::new(1, 0);
    let swamp = HexCoord::new(0, 1);
    let hills = HexCoord::new(-1, 0);
    let hexes = [
        (origin, Terrain::Plains),
        (desert, Terrain::Desert),
        (swamp, Terrain::Swamp),
        (hills, Terrain::Hills),
    ];

    let permutations = [
        [StackCard::MistForm, StackCard::DruidicPaths, StackCard::SongOfWind],
        [StackCard::MistForm, StackCard::SongOfWind, StackCard::DruidicPaths],
        [StackCard::DruidicPaths, StackCard::MistForm, StackCard::SongOfWind],
        [StackCard::DruidicPaths, StackCard::SongOfWind, StackCard::MistForm],
        [StackCard::SongOfWind, StackCard::MistForm, StackCard::DruidicPaths],
        [StackCard::SongOfWind, StackCard::DruidicPaths, StackCard::MistForm],
    ];

    for powered_druidic in [false, true] {
        for order in permutations {
            let (mut state, mut undo) = setup_solo_braevalar_in_turns(
                TimeOfDay::Day,
                &[CARD_MIST_FORM, CARD_BRAEVALAR_DRUIDIC_PATHS, CARD_SONG_OF_WIND],
                &hexes,
            );
            give_blue_mana(&mut state, 0, if powered_druidic { 2 } else { 1 });

            for step in order {
                match step {
                    StackCard::MistForm => {
                        let play = find_play_basic(&state, &undo, 0, CARD_MIST_FORM);
                        apply_checked(&mut state, &mut undo, 0, &play);
                    }
                    StackCard::DruidicPaths => {
                        if powered_druidic {
                            play_druidic_paths_powered_and_resolve(
                                &mut state,
                                &mut undo,
                                0,
                                Terrain::Desert,
                            );
                        } else {
                            play_druidic_paths_basic_and_resolve(
                                &mut state,
                                &mut undo,
                                0,
                                desert,
                            );
                        }
                    }
                    StackCard::SongOfWind => {
                        let play = find_play_basic(&state, &undo, 0, CARD_SONG_OF_WIND);
                        apply_checked(&mut state, &mut undo, 0, &play);
                    }
                }
            }

            let expected_move_before = if powered_druidic { 10 } else { 8 };
            assert_eq!(
                state.players[0].move_points, expected_move_before,
                "unexpected move total for powered={powered_druidic}, order={order:?}"
            );

            // Desert: Mist Form (replace 2) -> Druidic Paths (-1 min 2 => 2) -> Song of Wind (-1 min 0 => 1).
            assert_eq!(
                evaluate_move_entry(&state, 0, desert).cost,
                Some(1),
                "Desert must cost 1 regardless of order (powered={powered_druidic}, order={order:?})"
            );
            assert_legal_move_cost(&state, &undo, 0, desert, 1);

            // Swamp unaffected by Song of Wind, remains 2 from Mist Form.
            assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(2));
            assert_impassable(&state, &undo, 0, hills);

            // Executing Move onto Desert at cost 1 succeeds cleanly.
            apply_checked(
                &mut state,
                &mut undo,
                0,
                &LegalAction::Move {
                    target: desert,
                    cost: 1,
                },
            );
            assert_eq!(state.players[0].position, Some(desert));
            assert_eq!(state.players[0].move_points, expected_move_before - 1);
        }
    }
}

fn assert_no_druidic_or_mist_modifiers(state: &GameState) {
    assert!(
        !state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Card { card_id, .. }
                    if card_id.as_str() == CARD_BRAEVALAR_DRUIDIC_PATHS
                        || card_id.as_str() == CARD_MIST_FORM
            )
        }),
        "Druidic Paths and Mist Form modifiers must expire after EndTurn: {:?}",
        state.active_modifiers
    );
}

#[test]
fn real_end_turn_expires_modifiers_in_two_player_multiplayer() {
    let origin = HexCoord::new(0, 0);
    let swamp = HexCoord::new(1, 0);
    let forest = HexCoord::new(0, 1);
    let hills = HexCoord::new(-1, 0);
    let lake = HexCoord::new(0, -1);
    let mountain = HexCoord::new(1, -1);
    let plains = HexCoord::new(-1, 1);

    let mut cfg = full_conquest_2p();
    cfg.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Braevalar, Hero::Arythea],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();

    // Round 1 tactic selection is reversed: Player 1 picks first, then Player 0.
    assert_eq!(
        state.current_tactic_selector.as_ref().map(|id| id.as_str()),
        Some(state.players[1].id.as_str())
    );
    apply_checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_GREAT_START),
        },
    );
    assert_eq!(
        state.current_tactic_selector.as_ref().map(|id| id.as_str()),
        Some(state.players[0].id.as_str())
    );
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state.current_player_index, 0);

    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    replace_map_hexes(
        &mut state,
        &[
            (origin, Terrain::Plains),
            (swamp, Terrain::Swamp),
            (forest, Terrain::Forest),
            (hills, Terrain::Hills),
            (lake, Terrain::Lake),
            (mountain, Terrain::Mountain),
            (plains, Terrain::Plains),
        ],
    );
    state.map.hexes.get_mut(&origin.key()).unwrap().site = Some(mk_types::state::Site {
        site_type: mk_types::enums::SiteType::Portal,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    state.players[0].position = Some(origin);
    state.players[1].position = Some(origin);
    state.players[0].hand = vec![
        CardId::from(CARD_MIST_FORM),
        CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
    ];
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    give_blue_mana(&mut state, 0, 1);

    // Player 0 plays Mist Form basic + Druidic Paths basic targeting Swamp.
    let play_mist = find_play_basic(&state, &undo, 0, CARD_MIST_FORM);
    apply_checked(&mut state, &mut undo, 0, &play_mist);
    play_druidic_paths_basic_and_resolve(&mut state, &mut undo, 0, swamp);

    assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, forest).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, lake).cost, Some(2));
    assert_impassable(&state, &undo, 0, hills);
    assert_impassable(&state, &undo, 0, mountain);

    // Real EndTurn for Player 0 via apply_checked_action.
    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(state.current_player_index, 1);
    assert_eq!(state.round, 1);
    assert_no_druidic_or_mist_modifiers(&state);

    // Player 1 plays March (2 move points) and verifies only base-cost Plains is reachable.
    let p1_march = find_play_basic(&state, &undo, 1, CARD_MARCH);
    apply_checked(&mut state, &mut undo, 1, &p1_march);
    assert_eq!(state.players[1].move_points, 2);
    assert_eq!(evaluate_move_entry(&state, 1, swamp).cost, Some(5));
    assert_eq!(evaluate_move_entry(&state, 1, forest).cost, Some(3));
    assert_eq!(evaluate_move_entry(&state, 1, hills).cost, Some(3));
    assert_legal_move_cost(&state, &undo, 1, plains, 2);
    assert_no_legal_move(&state, &undo, 1, swamp);
    assert_no_legal_move(&state, &undo, 1, forest);
    assert_no_legal_move(&state, &undo, 1, hills);
    assert_impassable(&state, &undo, 1, lake);
    assert_impassable(&state, &undo, 1, mountain);

    apply_checked(&mut state, &mut undo, 1, &LegalAction::EndTurn);

    // Back to Player 0 on Turn 2: base terrain costs are fully restored.
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.round, 1);
    assert_no_druidic_or_mist_modifiers(&state);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let p0_march = find_play_basic(&state, &undo, 0, CARD_MARCH);
    apply_checked(&mut state, &mut undo, 0, &p0_march);
    assert_eq!(state.players[0].move_points, 2);
    assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(5));
    assert_eq!(evaluate_move_entry(&state, 0, forest).cost, Some(3));
    assert_eq!(evaluate_move_entry(&state, 0, hills).cost, Some(3));
    assert_legal_move_cost(&state, &undo, 0, plains, 2);
    assert_no_legal_move(&state, &undo, 0, swamp);
    assert_no_legal_move(&state, &undo, 0, forest);
    assert_no_legal_move(&state, &undo, 0, hills);
    assert_impassable(&state, &undo, 0, lake);
    assert_impassable(&state, &undo, 0, mountain);
}

#[test]
fn real_end_turn_expires_modifiers_in_solo_after_dummy_turn() {
    let origin = HexCoord::new(0, 0);
    let swamp = HexCoord::new(1, 0);
    let forest = HexCoord::new(0, 1);
    let hills = HexCoord::new(-1, 0);
    let lake = HexCoord::new(0, -1);
    let mountain = HexCoord::new(1, -1);
    let plains = HexCoord::new(-1, 1);

    let (mut state, mut undo) = setup_solo_braevalar_in_turns(
        TimeOfDay::Day,
        &[CARD_MIST_FORM, CARD_BRAEVALAR_DRUIDIC_PATHS],
        &[
            (origin, Terrain::Plains),
            (swamp, Terrain::Swamp),
            (forest, Terrain::Forest),
            (hills, Terrain::Hills),
            (lake, Terrain::Lake),
            (mountain, Terrain::Mountain),
            (plains, Terrain::Plains),
        ],
    );
    give_blue_mana(&mut state, 0, 1);

    let dummy_deck_before_t1 = state
        .dummy_player
        .as_ref()
        .expect("solo game must have dummy player")
        .deck
        .len();
    let turn_before_t1 = state.turn_number;

    // Turn 1: Play Mist Form basic + Druidic Paths basic (Hex mode on Swamp).
    let play_mist = find_play_basic(&state, &undo, 0, CARD_MIST_FORM);
    apply_checked(&mut state, &mut undo, 0, &play_mist);
    play_druidic_paths_basic_and_resolve(&mut state, &mut undo, 0, swamp);

    assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, forest).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, lake).cost, Some(2));
    assert_impassable(&state, &undo, 0, hills);
    assert_impassable(&state, &undo, 0, mountain);

    // End Turn 1 via real LegalAction::EndTurn -> dummy auto-turn runs -> Player 0 Turn 2.
    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(state.round, 1);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert!(
        state.turn_number > turn_before_t1,
        "turn_number must advance after EndTurn"
    );
    let dummy_deck_after_t1 = state.dummy_player.as_ref().unwrap().deck.len();
    assert!(
        dummy_deck_after_t1 < dummy_deck_before_t1,
        "dummy player must execute its auto-turn and draw cards during solo EndTurn"
    );

    // Turn 2: All Turn 1 modifiers expired; base terrain costs restored (verified with 2 move points).
    assert_no_druidic_or_mist_modifiers(&state);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
    ];
    let march_t2 = find_play_basic(&state, &undo, 0, CARD_MARCH);
    apply_checked(&mut state, &mut undo, 0, &march_t2);
    assert_eq!(state.players[0].move_points, 2);
    assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(5));
    assert_eq!(evaluate_move_entry(&state, 0, forest).cost, Some(3));
    assert_eq!(evaluate_move_entry(&state, 0, hills).cost, Some(3));
    assert_legal_move_cost(&state, &undo, 0, plains, 2);
    assert_no_legal_move(&state, &undo, 0, swamp);
    assert_no_legal_move(&state, &undo, 0, forest);
    assert_no_legal_move(&state, &undo, 0, hills);
    assert_impassable(&state, &undo, 0, lake);
    assert_impassable(&state, &undo, 0, mountain);

    // Turn 2: Play Druidic Paths powered (Terrain mode on Forest), then EndTurn -> Turn 3.
    give_blue_mana(&mut state, 0, 1);
    play_druidic_paths_powered_and_resolve(&mut state, &mut undo, 0, Terrain::Forest);
    assert_eq!(evaluate_move_entry(&state, 0, forest).cost, Some(2));
    assert_legal_move_cost(&state, &undo, 0, forest, 2);
    assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(5));

    let dummy_deck_before_t2 = state.dummy_player.as_ref().unwrap().deck.len();
    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(state.round, 1);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert!(state.dummy_player.as_ref().unwrap().deck.len() < dummy_deck_before_t2);
    assert_no_druidic_or_mist_modifiers(&state);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let march_t3 = find_play_basic(&state, &undo, 0, CARD_MARCH);
    apply_checked(&mut state, &mut undo, 0, &march_t3);
    assert_eq!(evaluate_move_entry(&state, 0, forest).cost, Some(3));
    assert_eq!(evaluate_move_entry(&state, 0, swamp).cost, Some(5));
    assert_legal_move_cost(&state, &undo, 0, plains, 2);
    assert_no_legal_move(&state, &undo, 0, forest);
    assert_no_legal_move(&state, &undo, 0, swamp);
    assert_impassable(&state, &undo, 0, lake);
    assert_impassable(&state, &undo, 0, mountain);
}
