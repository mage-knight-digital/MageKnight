//! Tests for coordinate-specific terrain cost modifiers (#749).

use mk_data::{
    cards::{CARD_BRAEVALAR_DRUIDIC_PATHS, CARD_SWIFTNESS},
    enemies::{ENEMY_PROWLERS, ENEMY_ZOMBIE_HORDE},
    enemy_piles::format_enemy_token_id,
};
use mk_engine::{
    action_pipeline::{
        apply_checked_action, apply_legal_action, expire_modifiers_turn_end, ApplyError,
        CheckedApplyError,
    },
    combat::execute_enter_combat,
    effect_queue::{DrainResult, EffectQueue},
    legal_actions::enumerate_legal_actions_with_undo,
    movement::{evaluate_move_entry, get_effective_terrain_cost},
    setup::{create_solo_game, create_two_player_game},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, Terrain, TileId, TimeOfDay},
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, ModifierId, PlayerId},
    legal_action::LegalAction,
    modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        RuleOverride, TerrainOrAll,
    },
    pending::{ActivePending, PendingTerrainCostReduction, TerrainCostReductionMode},
    state::{GameState, HexState, ManaToken, ManaTokenSource, PlayerFlags},
};

const PLAYER_0_ID: &str = "player_0";
const MOD_A: &str = "test_mod_a";
const MOD_B: &str = "test_mod_b";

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

fn terrain_cost_modifier(
    id: &str,
    player_id: &str,
    terrain: TerrainOrAll,
    amount: i32,
    minimum: u32,
    replace_cost: Option<u32>,
    coordinate: Option<HexCoord>,
) -> ActiveModifier {
    let pid = PlayerId::from(player_id);
    ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::TerrainCost {
            terrain,
            amount,
            minimum,
            replace_cost,
            coordinate,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    }
}

fn setup_braevalar_state(hexes: &[(HexCoord, Terrain)]) -> GameState {
    let mut state = create_solo_game(42, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)];
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.map.hexes.clear();
    for &(coord, terrain) in hexes {
        insert_hex(&mut state, coord, terrain);
    }
    state
}

#[test]
fn resolve_hex_cost_reduction_only_affects_selected_coordinate() {
    let origin = HexCoord::new(0, 0);
    let target_swamp = HexCoord::new(1, 0);
    let other_swamp = HexCoord::new(0, 1);
    let mut state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (target_swamp, Terrain::Swamp),
        (other_swamp, Terrain::Swamp),
    ]);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_basic = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id }
                    if card_id.as_str() == CARD_BRAEVALAR_DRUIDIC_PATHS
            )
        })
        .expect("Druidic Paths basic should be playable")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &play_basic, epoch).unwrap();

    let epoch = state.action_epoch;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve_target = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveHexCostReduction { coordinate } if *coordinate == target_swamp))
        .expect("ResolveHexCostReduction for target_swamp should be legal")
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &resolve_target, epoch).unwrap();

    assert_eq!(
        evaluate_move_entry(&state, 0, target_swamp).cost,
        Some(4),
        "Selected Swamp hex should be reduced from 5 by -1 to 4"
    );
    assert_eq!(
        evaluate_move_entry(&state, 0, other_swamp).cost,
        Some(5),
        "Unselected Swamp hex must keep its base cost of 5"
    );

    // Legal move enumeration agrees with evaluate_move_entry: with 4 move points,
    // only target_swamp is affordable.
    state.players[0].move_points = 4;
    let legal_moves = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal_moves.actions.iter().any(|a| matches!(
            a,
            LegalAction::Move { target, cost } if *target == target_swamp && *cost == 4
        )),
        "Selected Swamp hex should be legally enterable at cost 4"
    );
    assert!(
        !legal_moves
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == other_swamp)),
        "Unselected Swamp hex (cost 5) must not be legally enterable with 4 move points"
    );

    // Turn-end expiration removes the coordinate-specific modifier.
    let pid = state.players[0].id.clone();
    expire_modifiers_turn_end(&mut state.active_modifiers, &pid);
    assert_eq!(
        evaluate_move_entry(&state, 0, target_swamp).cost,
        Some(5),
        "Selected Swamp hex should return to base cost 5 after turn-end expiration"
    );
}

#[test]
fn resolve_hex_cost_reduction_clamps_minimum_and_keeps_impassable_blocked() {
    let origin = HexCoord::new(0, 0);
    let target_plains = HexCoord::new(1, 0);
    let target_forest = HexCoord::new(0, 1);
    let other_forest = HexCoord::new(1, -1);
    let target_mountain = HexCoord::new(-1, 0);
    let mut state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (target_plains, Terrain::Plains),
        (target_forest, Terrain::Forest),
        (other_forest, Terrain::Forest),
        (target_mountain, Terrain::Mountain),
    ]);

    // Resolve Plains (Day base cost 2) with -1 min 2 -> clamped at 2, not reduced to 1.
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_plains,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        evaluate_move_entry(&state, 0, target_plains).cost,
        Some(2),
        "Plains (cost 2) reduced by -1 with minimum 2 must stay clamped at 2"
    );

    // Resolve Forest (Day base cost 3) with -1 min 2 -> 2, while other_forest stays 3.
    state.players[0].pending.active = Some(ActivePending::TerrainCostReduction(
        PendingTerrainCostReduction {
            mode: TerrainCostReductionMode::Hex,
            reduction: -1,
            minimum_cost: 2,
            source_card_id: Some(CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)),
            available_coordinates: vec![target_forest],
            available_terrains: Vec::new(),
        },
    ));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_forest,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(evaluate_move_entry(&state, 0, target_forest).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, other_forest).cost, Some(3));

    // Selecting an impassable Mountain hex must NOT make it passable.
    state.players[0].pending.active = Some(ActivePending::TerrainCostReduction(
        PendingTerrainCostReduction {
            mode: TerrainCostReductionMode::Hex,
            reduction: -1,
            minimum_cost: 2,
            source_card_id: Some(CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)),
            available_coordinates: vec![target_mountain],
            available_terrains: Vec::new(),
        },
    ));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_mountain,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        evaluate_move_entry(&state, 0, target_mountain).cost,
        None,
        "Additive coordinate reduction must not make impassable Mountain passable"
    );
}

#[test]
fn resolve_terrain_cost_reduction_reduces_terrain_instead_of_replacing_cost() {
    let origin = HexCoord::new(0, 0);
    let swamp_a = HexCoord::new(1, 0);
    let swamp_b = HexCoord::new(0, 1);
    let forest = HexCoord::new(-1, 0);
    let mut state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (swamp_a, Terrain::Swamp),
        (swamp_b, Terrain::Swamp),
        (forest, Terrain::Forest),
    ]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Swamp,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(evaluate_move_entry(&state, 0, swamp_a).cost, Some(4));
    assert_eq!(evaluate_move_entry(&state, 0, swamp_b).cost, Some(4));
    assert_eq!(evaluate_move_entry(&state, 0, forest).cost, Some(3));
}

#[test]
fn invalid_cost_reduction_resolution_leaves_state_and_undo_unchanged() {
    let origin = HexCoord::new(0, 0);
    let valid_hex = HexCoord::new(1, 0);
    let missing_hex = HexCoord::new(9, 9);
    let mut state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (valid_hex, Terrain::Swamp),
    ]);
    // Include a coordinate that isn't on the map to exercise the post-list map lookup guard.
    state.players[0].pending.active = Some(ActivePending::TerrainCostReduction(
        PendingTerrainCostReduction {
            mode: TerrainCostReductionMode::Hex,
            reduction: -2,
            minimum_cost: 2,
            source_card_id: Some(CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)),
            available_coordinates: vec![valid_hex, missing_hex],
            available_terrains: Vec::new(),
        },
    ));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: missing_hex,
        },
        epoch,
    );
    assert!(err.is_err(), "Missing map hex should be rejected");
    assert!(
        state.players[0].pending.active.is_some(),
        "Rejected hex cost reduction must preserve pending state"
    );
    assert!(
        state.active_modifiers.is_empty(),
        "Rejected hex cost reduction must not push a modifier"
    );
    assert!(
        !undo.can_undo(),
        "Rejected hex cost reduction must not mutate UndoStack"
    );

    // Invalid terrain resolution also preserves pending state and UndoStack.
    state.players[0].pending.active = Some(ActivePending::TerrainCostReduction(
        PendingTerrainCostReduction {
            mode: TerrainCostReductionMode::Terrain,
            reduction: -2,
            minimum_cost: 2,
            source_card_id: Some(CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)),
            available_coordinates: Vec::new(),
            available_terrains: vec![Terrain::Forest],
        },
    ));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Swamp,
        },
        epoch,
    );
    assert!(err.is_err(), "Unavailable terrain should be rejected");
    assert!(state.players[0].pending.active.is_some());
    assert!(state.active_modifiers.is_empty());
    assert!(!undo.can_undo());
}

#[test]
fn coordinate_modifier_filtering_and_player_isolation() {
    let target = HexCoord::new(1, 0);
    let other = HexCoord::new(2, 0);
    let pid = PlayerId::from(PLAYER_0_ID);

    // 1. Coordinate-only modifier (TerrainOrAll::All + Some(target)) matches only Some(target).
    let coord_mod = vec![terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::All,
        -2,
        1,
        None,
        Some(target),
    )];
    assert_eq!(
        get_effective_terrain_cost(Terrain::Swamp, TimeOfDay::Day, Some(target), &coord_mod, &pid),
        Some(3)
    );
    assert_eq!(
        get_effective_terrain_cost(Terrain::Swamp, TimeOfDay::Day, Some(other), &coord_mod, &pid),
        Some(5)
    );
    assert_eq!(
        get_effective_terrain_cost(Terrain::Swamp, TimeOfDay::Day, None, &coord_mod, &pid),
        Some(5)
    );

    // 2. Coordinate + Specific terrain modifier requires BOTH coordinate and terrain to match.
    let typed_coord_mod = vec![terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Forest),
        -1,
        1,
        None,
        Some(target),
    )];
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Forest,
            TimeOfDay::Day,
            Some(target),
            &typed_coord_mod,
            &pid
        ),
        Some(2)
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Hills,
            TimeOfDay::Day,
            Some(target),
            &typed_coord_mod,
            &pid
        ),
        Some(3)
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Forest,
            TimeOfDay::Day,
            Some(other),
            &typed_coord_mod,
            &pid
        ),
        Some(3)
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Forest,
            TimeOfDay::Day,
            None,
            &typed_coord_mod,
            &pid
        ),
        Some(3)
    );

    // 3. Coordinate-scoped replace_cost makes ONLY the target impassable hex passable.
    let mountain_coord_replace = vec![terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Mountain),
        0,
        0,
        Some(3),
        Some(target),
    )];
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Mountain,
            TimeOfDay::Day,
            Some(target),
            &mountain_coord_replace,
            &pid
        ),
        Some(3)
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Mountain,
            TimeOfDay::Day,
            Some(other),
            &mountain_coord_replace,
            &pid
        ),
        None
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Mountain,
            TimeOfDay::Day,
            None,
            &mountain_coord_replace,
            &pid
        ),
        None
    );

    // 4. SelfScope coordinate modifier does not leak to another player.
    let mut state = create_two_player_game(42, Hero::Braevalar, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    insert_hex(&mut state, target, Terrain::Swamp);
    let p0_id = state.players[0].id.as_str().to_string();
    state.active_modifiers.push(terrain_cost_modifier(
        MOD_A,
        &p0_id,
        TerrainOrAll::All,
        -2,
        2,
        None,
        Some(target),
    ));
    assert_eq!(evaluate_move_entry(&state, 0, target).cost, Some(3));
    assert_eq!(
        evaluate_move_entry(&state, 1, target).cost,
        Some(5),
        "Player 0's coordinate modifier must not leak to Player 1"
    );
}

#[test]
fn terrain_type_vs_coordinate_modifier_priority_and_stacking() {
    let target = HexCoord::new(1, 0);
    let other = HexCoord::new(2, 0);
    let pid = PlayerId::from(PLAYER_0_ID);

    // 1. Coordinate replace_cost overrides terrain-specific replace_cost in BOTH insertion orders
    //    (even when the coordinate replace_cost is higher, proving specificity wins over min).
    let terrain_replace_low = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Swamp),
        0,
        0,
        Some(2),
        None,
    );
    let coord_replace_high = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::All,
        0,
        0,
        Some(4),
        Some(target),
    );
    for mods in [
        vec![terrain_replace_low.clone(), coord_replace_high.clone()],
        vec![coord_replace_high, terrain_replace_low],
    ] {
        assert_eq!(
            get_effective_terrain_cost(Terrain::Swamp, TimeOfDay::Day, Some(target), &mods, &pid),
            Some(4),
            "Coordinate replace_cost should take priority over terrain-type replace_cost"
        );
        assert_eq!(
            get_effective_terrain_cost(Terrain::Swamp, TimeOfDay::Day, Some(other), &mods, &pid),
            Some(2),
            "Other Swamp hex should still use terrain-type replace_cost"
        );
    }

    // 2. Terrain-specific replace_cost overrides All-terrain replace_cost in BOTH insertion orders
    //    (using a higher Terrain replacement cost than All to distinguish specificity from min).
    let all_replace = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::All,
        0,
        0,
        Some(2),
        None,
    );
    let swamp_replace = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Swamp),
        0,
        0,
        Some(3),
        None,
    );
    for mods in [
        vec![all_replace.clone(), swamp_replace.clone()],
        vec![swamp_replace, all_replace],
    ] {
        assert_eq!(
            get_effective_terrain_cost(Terrain::Swamp, TimeOfDay::Day, Some(target), &mods, &pid),
            Some(3)
        );
        assert_eq!(
            get_effective_terrain_cost(Terrain::Forest, TimeOfDay::Day, Some(target), &mods, &pid),
            Some(2)
        );
    }

    // 3. Same-tier replace_cost modifiers pick the lowest cost regardless of insertion order.
    let lake_two = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Lake),
        0,
        0,
        Some(2),
        None,
    );
    let lake_zero = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Lake),
        0,
        0,
        Some(0),
        None,
    );
    for mods in [
        vec![lake_two.clone(), lake_zero.clone()],
        vec![lake_zero, lake_two],
    ] {
        assert_eq!(
            get_effective_terrain_cost(Terrain::Lake, TimeOfDay::Day, Some(target), &mods, &pid),
            Some(0)
        );
    }

    // 4. Terrain replace_cost (e.g. Secret Ways Mountain=5) + coordinate reduction (-2 min 2)
    //    applies the reduction on top of replace_cost in BOTH insertion orders.
    let mtn_replace = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Mountain),
        0,
        0,
        Some(5),
        None,
    );
    let coord_reduce = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::All,
        -2,
        2,
        None,
        Some(target),
    );
    for mods in [
        vec![mtn_replace.clone(), coord_reduce.clone()],
        vec![coord_reduce, mtn_replace],
    ] {
        assert_eq!(
            get_effective_terrain_cost(Terrain::Mountain, TimeOfDay::Day, Some(target), &mods, &pid),
            Some(3)
        );
        assert_eq!(
            get_effective_terrain_cost(Terrain::Mountain, TimeOfDay::Day, Some(other), &mods, &pid),
            Some(5)
        );
    }

    // 5. Stacking additive modifiers with different minimums (min 2 + min 0) applies
    //    stricter-floor reduction before looser-floor reduction regardless of order.
    let coord_min_2 = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::All,
        -1,
        2,
        None,
        Some(target),
    );
    let forest_min_0 = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Forest),
        -1,
        0,
        None,
        None,
    );
    for mods in [
        vec![coord_min_2.clone(), forest_min_0.clone()],
        vec![forest_min_0, coord_min_2],
    ] {
        assert_eq!(
            get_effective_terrain_cost(Terrain::Forest, TimeOfDay::Day, Some(target), &mods, &pid),
            Some(1),
            "Forest (3) with -1 (min 2) and -1 (min 0) should reduce to 1 regardless of order"
        );
        assert_eq!(
            get_effective_terrain_cost(Terrain::Forest, TimeOfDay::Day, Some(other), &mods, &pid),
            Some(2),
            "Other Forest hex receives only terrain-wide -1"
        );
    }

    // 6. A reduction modifier's minimum never raises a cost that is already lower.
    let lake_free = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::Specific(Terrain::Lake),
        0,
        0,
        Some(0),
        None,
    );
    let all_min_2 = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::All,
        -1,
        2,
        None,
        None,
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Lake,
            TimeOfDay::Day,
            Some(target),
            &[lake_free, all_min_2],
            &pid
        ),
        Some(0),
        "Reduction with minimum 2 must not raise a 0-cost Lake up to 2"
    );

    // 7. Positive additive modifiers increase passable terrain cost, stack with reductions,
    //    and still do not make impassable terrain passable.
    let coord_increase = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::All,
        2,
        0,
        None,
        Some(target),
    );
    let all_reduce_min_2 = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::All,
        -1,
        2,
        None,
        None,
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Plains,
            TimeOfDay::Day,
            Some(target),
            std::slice::from_ref(&coord_increase),
            &pid
        ),
        Some(4),
        "Coordinate +2 modifier should raise Plains (2) to 4 on target"
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Plains,
            TimeOfDay::Day,
            Some(other),
            std::slice::from_ref(&coord_increase),
            &pid
        ),
        Some(2),
        "Coordinate +2 modifier must not affect other hexes"
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Mountain,
            TimeOfDay::Day,
            Some(target),
            std::slice::from_ref(&coord_increase),
            &pid
        ),
        None,
        "Additive increase must not make impassable Mountain passable"
    );
    for mods in [
        vec![coord_increase.clone(), all_reduce_min_2.clone()],
        vec![all_reduce_min_2, coord_increase],
    ] {
        assert_eq!(
            get_effective_terrain_cost(Terrain::Plains, TimeOfDay::Day, Some(target), &mods, &pid),
            Some(3),
            "Plains (2) + 2 - 1 (min 2) should equal 3 regardless of insertion order"
        );
    }

    // 8. Large unsigned replacement costs and minimum floors above i32::MAX do not wrap negative.
    let high_replace_value = (i32::MAX as u32) + 1;
    let high_replace = terrain_cost_modifier(
        MOD_A,
        PLAYER_0_ID,
        TerrainOrAll::All,
        0,
        0,
        Some(high_replace_value),
        Some(target),
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Forest,
            TimeOfDay::Day,
            Some(target),
            std::slice::from_ref(&high_replace),
            &pid
        ),
        Some(high_replace_value),
        "Replacement cost above i32::MAX must remain unsigned"
    );
    let high_minimum_reduction = terrain_cost_modifier(
        MOD_B,
        PLAYER_0_ID,
        TerrainOrAll::All,
        -1,
        high_replace_value,
        None,
        Some(target),
    );
    assert_eq!(
        get_effective_terrain_cost(
            Terrain::Forest,
            TimeOfDay::Day,
            Some(target),
            std::slice::from_ref(&high_minimum_reduction),
            &pid
        ),
        Some(3),
        "Minimum floor above i32::MAX must not wrap negative and reduce Forest below 3"
    );
}

#[test]
fn undo_after_cost_reduction_restores_pending_and_allows_reselection() {
    // 1. Hex mode: resolve swamp_a, undo, confirm pending returns & modifier disappears, then resolve swamp_b.
    let origin = HexCoord::new(0, 0);
    let swamp_a = HexCoord::new(1, 0);
    let swamp_b = HexCoord::new(0, 1);
    let mut state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (swamp_a, Terrain::Swamp),
        (swamp_b, Terrain::Swamp),
    ]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: swamp_a,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(evaluate_move_entry(&state, 0, swamp_a).cost, Some(4));
    assert_eq!(evaluate_move_entry(&state, 0, swamp_b).cost, Some(5));
    assert!(undo.can_undo(), "Successful hex resolution should push an undo snapshot");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::TerrainCostReduction(ref tcr))
                if tcr.mode == TerrainCostReductionMode::Hex
        ),
        "Undo must restore pending Hex cost reduction"
    );
    assert!(
        state.active_modifiers.is_empty(),
        "Undo must remove the coordinate modifier"
    );
    assert_eq!(evaluate_move_entry(&state, 0, swamp_a).cost, Some(5));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve_b = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveHexCostReduction { coordinate } if *coordinate == swamp_b))
        .expect("ResolveHexCostReduction for swamp_b should be available after Undo")
        .clone();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &resolve_b, epoch).unwrap();
    assert_eq!(evaluate_move_entry(&state, 0, swamp_a).cost, Some(5));
    assert_eq!(evaluate_move_entry(&state, 0, swamp_b).cost, Some(4));

    // 2. Terrain mode: resolve Swamp, undo, confirm pending returns & modifier disappears, then resolve Desert.
    let desert = HexCoord::new(-1, 0);
    let mut state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (swamp_a, Terrain::Swamp),
        (desert, Terrain::Desert),
    ]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Swamp,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(evaluate_move_entry(&state, 0, swamp_a).cost, Some(4));
    assert_eq!(evaluate_move_entry(&state, 0, desert).cost, Some(5));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::TerrainCostReduction(ref tcr))
                if tcr.mode == TerrainCostReductionMode::Terrain
        ),
        "Undo must restore pending Terrain cost reduction"
    );
    assert!(state.active_modifiers.is_empty());
    assert_eq!(evaluate_move_entry(&state, 0, swamp_a).cost, Some(5));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve_desert = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ResolveTerrainCostReduction { terrain } if *terrain == Terrain::Desert))
        .expect("ResolveTerrainCostReduction for Desert should be available after Undo")
        .clone();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &resolve_desert, epoch).unwrap();
    assert_eq!(evaluate_move_entry(&state, 0, swamp_a).cost, Some(5));
    assert_eq!(evaluate_move_entry(&state, 0, desert).cost, Some(4));
}

fn assert_checked_rejected_preserving_state(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
    expected_epoch: u64,
    expect_stale: bool,
) {
    let pending_before = state.players[0].pending.active.clone();
    let epoch_before = state.action_epoch;
    let modifiers_before = state.active_modifiers.len();
    let undo_before = undo.can_undo();
    let undo_depth_before = undo.depth();

    let err = apply_checked_action(state, undo, player_idx, action, expected_epoch)
        .expect_err("expected apply_checked_action to reject invalid action");

    if expect_stale {
        assert!(
            matches!(
                err,
                CheckedApplyError::StaleActionSet {
                    expected,
                    got
                } if expected == epoch_before && got == expected_epoch
            ),
            "expected StaleActionSet, got {err:?}"
        );
    } else {
        assert!(
            matches!(err, CheckedApplyError::ActionNotLegal),
            "expected ActionNotLegal, got {err:?}"
        );
    }

    assert_eq!(state.action_epoch, epoch_before);
    assert_eq!(state.active_modifiers.len(), modifiers_before);
    assert_eq!(undo.can_undo(), undo_before);
    assert_eq!(undo.depth(), undo_depth_before);
    match (&pending_before, &state.players[0].pending.active) {
        (None, None) => {}
        (
            Some(ActivePending::TerrainCostReduction(before)),
            Some(ActivePending::TerrainCostReduction(after)),
        ) => {
            assert_eq!(before.mode, after.mode);
            assert_eq!(before.reduction, after.reduction);
            assert_eq!(before.minimum_cost, after.minimum_cost);
            assert_eq!(before.source_card_id, after.source_card_id);
            assert_eq!(before.available_coordinates, after.available_coordinates);
            assert_eq!(before.available_terrains, after.available_terrains);
        }
        _ => panic!("pending.active changed on rejected checked action"),
    }
}

#[test]
fn apply_checked_action_rejects_invalid_and_allows_valid_cost_reductions() {
    let origin = HexCoord::new(0, 0);
    let target_swamp = HexCoord::new(1, 0);
    let lake_hex = HexCoord::new(0, 1);
    let desert_hex = HexCoord::new(-1, 0);

    // 1. Hex mode rejections + valid checked completion in two-player game.
    let mut state = create_two_player_game(42, Hero::Braevalar, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)];
    state.players[0].position = Some(origin);
    state.map.hexes.clear();
    insert_hex(&mut state, origin, Terrain::Plains);
    insert_hex(&mut state, target_swamp, Terrain::Swamp);
    insert_hex(&mut state, lake_hex, Terrain::Lake);
    insert_hex(&mut state, desert_hex, Terrain::Desert);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Missing pending -> ActionNotLegal.
    assert_checked_rejected_preserving_state(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_swamp,
        },
        epoch,
        false,
    );
    assert_checked_rejected_preserving_state(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Swamp,
        },
        epoch,
        false,
    );

    // Play basic via checked action -> installs Hex mode pending.
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    // Stale epoch -> StaleActionSet.
    assert_checked_rejected_preserving_state(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_swamp,
        },
        epoch.saturating_sub(1),
        true,
    );
    // Out-of-turn player -> ActionNotLegal.
    assert_checked_rejected_preserving_state(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_swamp,
        },
        epoch,
        false,
    );
    // Cross-mode mismatch -> ActionNotLegal.
    assert_checked_rejected_preserving_state(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Swamp,
        },
        epoch,
        false,
    );
    // Map-present disallowed coordinates (player_pos and Lake) -> ActionNotLegal.
    assert_checked_rejected_preserving_state(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction { coordinate: origin },
        epoch,
        false,
    );
    assert_checked_rejected_preserving_state(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: lake_hex,
        },
        epoch,
        false,
    );

    // Direct apply_legal_action (bypassing checked enumeration) also rejects map-present disallowed coords.
    let mut direct_state = state.clone();
    let mut direct_undo = UndoStack::new();
    let direct_epoch = direct_state.action_epoch;
    let direct_err = apply_legal_action(
        &mut direct_state,
        &mut direct_undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: lake_hex,
        },
        direct_epoch,
    )
    .expect_err("direct apply_resolve_hex_cost_reduction must reject Lake hex");
    assert!(matches!(direct_err, ApplyError::InternalError(_)));
    assert!(direct_state.players[0].pending.active.is_some());
    assert!(direct_state.active_modifiers.is_empty());
    assert!(!direct_undo.can_undo());

    // Valid checked hex resolution succeeds.
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: target_swamp,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(evaluate_move_entry(&state, 0, target_swamp).cost, Some(4));

    // 2. Terrain mode rejections + valid checked completion.
    let mut t_state = create_two_player_game(42, Hero::Braevalar, Hero::Tovak);
    t_state.round_phase = RoundPhase::PlayerTurns;
    t_state.time_of_day = TimeOfDay::Day;
    t_state.source.dice.clear();
    t_state.players[0].hand = vec![CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS)];
    t_state.players[0].position = Some(origin);
    t_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    t_state.map.hexes.clear();
    insert_hex(&mut t_state, origin, Terrain::Plains);
    insert_hex(&mut t_state, desert_hex, Terrain::Desert);

    let mut t_undo = UndoStack::new();
    let epoch = t_state.action_epoch;
    apply_checked_action(
        &mut t_state,
        &mut t_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    let epoch = t_state.action_epoch;
    // Cross-mode mismatch in Terrain mode -> ActionNotLegal.
    assert_checked_rejected_preserving_state(
        &mut t_state,
        &mut t_undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: desert_hex,
        },
        epoch,
        false,
    );
    // Out-of-turn player in Terrain mode -> ActionNotLegal.
    assert_checked_rejected_preserving_state(
        &mut t_state,
        &mut t_undo,
        1,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Desert,
        },
        epoch,
        false,
    );
    // Unavailable terrains -> ActionNotLegal.
    for blocked_terrain in [Terrain::Ocean, Terrain::Lake, Terrain::Mountain] {
        assert_checked_rejected_preserving_state(
            &mut t_state,
            &mut t_undo,
            0,
            &LegalAction::ResolveTerrainCostReduction {
                terrain: blocked_terrain,
            },
            epoch,
            false,
        );
    }

    // Direct apply_legal_action (bypassing checked enumeration) also rejects unavailable terrains.
    let mut direct_t_state = t_state.clone();
    let mut direct_t_undo = UndoStack::new();
    let direct_t_epoch = direct_t_state.action_epoch;
    let direct_t_err = apply_legal_action(
        &mut direct_t_state,
        &mut direct_t_undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Lake,
        },
        direct_t_epoch,
    )
    .expect_err("direct apply_resolve_terrain_cost_reduction must reject Lake");
    assert!(matches!(direct_t_err, ApplyError::InternalError(_)));
    assert!(direct_t_state.players[0].pending.active.is_some());
    assert!(direct_t_state.active_modifiers.is_empty());
    assert!(!direct_t_undo.can_undo());
    assert_eq!(direct_t_undo.depth(), 0);

    // Valid checked terrain resolution succeeds.
    apply_checked_action(
        &mut t_state,
        &mut t_undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Desert,
        },
        epoch,
    )
    .unwrap();
    assert!(t_state.players[0].pending.active.is_none());
    assert_eq!(evaluate_move_entry(&t_state, 0, desert_hex).cost, Some(4));
}

#[test]
fn parameterized_cost_reduction_and_custom_source_card_id_propagate_to_modifier() {
    let origin = HexCoord::new(0, 0);
    let swamp_hex = HexCoord::new(1, 0);
    let plains_hex = HexCoord::new(0, 1);
    let custom_source = CardId::from(CARD_SWIFTNESS);

    // 1. Parameterized Hex reduction (-2, min 1) with custom source_card_id.
    let mut hex_state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (swamp_hex, Terrain::Swamp),
        (plains_hex, Terrain::Plains),
    ]);
    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::SelectHexForCostReduction {
            reduction: -2,
            minimum_cost: 1,
        },
        Some(custom_source.clone()),
    );
    assert!(matches!(
        queue.drain(&mut hex_state, 0),
        DrainResult::PendingSet
    ));
    let Some(ActivePending::TerrainCostReduction(ref tcr)) = hex_state.players[0].pending.active
    else {
        panic!("expected TerrainCostReduction pending");
    };
    assert_eq!(tcr.reduction, -2);
    assert_eq!(tcr.minimum_cost, 1);
    assert_eq!(tcr.source_card_id.as_ref(), Some(&custom_source));

    let mut undo = UndoStack::new();
    let epoch = hex_state.action_epoch;
    apply_checked_action(
        &mut hex_state,
        &mut undo,
        0,
        &LegalAction::ResolveHexCostReduction {
            coordinate: plains_hex,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(evaluate_move_entry(&hex_state, 0, plains_hex).cost, Some(1));
    assert_eq!(evaluate_move_entry(&hex_state, 0, swamp_hex).cost, Some(5));
    assert_eq!(hex_state.active_modifiers.len(), 1);
    assert!(
        matches!(
            &hex_state.active_modifiers[0].source,
            ModifierSource::Card { card_id, player_id }
                if *card_id == custom_source && *player_id == hex_state.players[0].id
        ),
        "unexpected modifier source: {:?}",
        hex_state.active_modifiers[0].source
    );
    assert!(
        matches!(
            &hex_state.active_modifiers[0].effect,
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: -2,
                minimum: 1,
                replace_cost: None,
                coordinate: Some(coord),
            } if *coord == plains_hex
        ),
        "unexpected modifier effect: {:?}",
        hex_state.active_modifiers[0].effect
    );

    // 2. Parameterized Terrain reduction (-2, min 1) with custom source_card_id.
    let mut terrain_state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (swamp_hex, Terrain::Swamp),
        (plains_hex, Terrain::Plains),
    ]);
    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::SelectTerrainForCostReduction {
            reduction: -2,
            minimum_cost: 1,
        },
        Some(custom_source.clone()),
    );
    assert!(matches!(
        queue.drain(&mut terrain_state, 0),
        DrainResult::PendingSet
    ));
    let Some(ActivePending::TerrainCostReduction(ref tcr)) =
        terrain_state.players[0].pending.active
    else {
        panic!("expected TerrainCostReduction pending");
    };
    assert_eq!(tcr.reduction, -2);
    assert_eq!(tcr.minimum_cost, 1);
    assert_eq!(tcr.source_card_id.as_ref(), Some(&custom_source));

    let mut undo = UndoStack::new();
    let epoch = terrain_state.action_epoch;
    apply_checked_action(
        &mut terrain_state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Swamp,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(evaluate_move_entry(&terrain_state, 0, swamp_hex).cost, Some(3));
    assert_eq!(evaluate_move_entry(&terrain_state, 0, plains_hex).cost, Some(2));
    assert_eq!(terrain_state.active_modifiers.len(), 1);
    assert!(
        matches!(
            &terrain_state.active_modifiers[0].source,
            ModifierSource::Card { card_id, player_id }
                if *card_id == custom_source && *player_id == terrain_state.players[0].id
        ),
        "unexpected modifier source: {:?}",
        terrain_state.active_modifiers[0].source
    );
    assert!(
        matches!(
            &terrain_state.active_modifiers[0].effect,
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Swamp),
                amount: -2,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            }
        ),
        "unexpected modifier effect: {:?}",
        terrain_state.active_modifiers[0].effect
    );
}

#[test]
fn druidic_paths_powered_reduces_night_desert_from_3_to_2() {
    let origin = HexCoord::new(0, 0);
    let target_desert = HexCoord::new(1, 0);
    let target_plains = HexCoord::new(1, -1);
    let target_forest = HexCoord::new(0, 1);
    let mut state = setup_braevalar_state(&[
        (origin, Terrain::Plains),
        (target_desert, Terrain::Desert),
        (target_plains, Terrain::Plains),
        (target_forest, Terrain::Forest),
    ]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    assert_eq!(evaluate_move_entry(&state, 0, target_desert).cost, Some(3));
    assert_eq!(evaluate_move_entry(&state, 0, target_plains).cost, Some(2));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .contains(&LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Desert,
        }));

    let epoch = state.action_epoch;
    apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Desert,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(evaluate_move_entry(&state, 0, target_desert).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, target_plains).cost, Some(2));
    assert_eq!(evaluate_move_entry(&state, 0, target_forest).cost, Some(5));
}

#[test]
fn druidic_paths_playability_gating_interaction_and_combat() {
    let has_basic = |state: &GameState, undo: &UndoStack| {
        enumerate_legal_actions_with_undo(state, 0, undo)
            .actions
            .iter()
            .any(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardBasic { card_id, .. }
                        if card_id.as_str() == CARD_BRAEVALAR_DRUIDIC_PATHS
                )
            })
    };
    let has_powered = |state: &GameState, undo: &UndoStack| {
        enumerate_legal_actions_with_undo(state, 0, undo)
            .actions
            .iter()
            .any(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, .. }
                        if card_id.as_str() == CARD_BRAEVALAR_DRUIDIC_PATHS
                )
            })
    };

    // 1. Suppressed while interacting (pure-Move card).
    let mut interacting_state = setup_braevalar_state(&[(HexCoord::new(0, 0), Terrain::Plains)]);
    interacting_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let undo = UndoStack::new();
    assert!(has_basic(&interacting_state, &undo));
    assert!(has_powered(&interacting_state, &undo));

    interacting_state.players[0]
        .flags
        .insert(PlayerFlags::IS_INTERACTING);
    assert!(!has_basic(&interacting_state, &undo));
    assert!(!has_powered(&interacting_state, &undo));

    // 2. Dominated in RangedSiege / Block / Attack against non-cumbersome enemy without MoveCardsInCombat.
    let mut combat_state = setup_braevalar_state(&[(HexCoord::new(0, 0), Terrain::Plains)]);
    combat_state.players[0].units.clear();
    combat_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let prowlers = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    execute_enter_combat(&mut combat_state, 0, &prowlers, false, None, Default::default())
        .unwrap();

    assert!(!has_basic(&combat_state, &undo));
    assert!(!has_powered(&combat_state, &undo));

    combat_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    assert!(!has_basic(&combat_state, &undo));
    assert!(!has_powered(&combat_state, &undo));

    combat_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(!has_basic(&combat_state, &undo));
    assert!(!has_powered(&combat_state, &undo));

    // MoveCardsInCombat rule override unlocks play in RangedSiege and Block (while Attack remains dominated).
    let pid = combat_state.players[0].id.clone();
    combat_state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_A),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWIFTNESS),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::MoveCardsInCombat,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    assert!(!has_basic(&combat_state, &undo));
    assert!(!has_powered(&combat_state, &undo));
    combat_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    assert!(has_basic(&combat_state, &undo));
    assert!(has_powered(&combat_state, &undo));
    combat_state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    assert!(has_basic(&combat_state, &undo));
    assert!(has_powered(&combat_state, &undo));

    // 3. Playable in Block phase against a Cumbersome enemy (move points can cancel attack).
    let mut cumb_state = setup_braevalar_state(&[(HexCoord::new(0, 0), Terrain::Plains)]);
    cumb_state.players[0].units.clear();
    cumb_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let zombies = vec![EnemyTokenId::from(format_enemy_token_id(
        ENEMY_ZOMBIE_HORDE,
        1,
    ))];
    execute_enter_combat(&mut cumb_state, 0, &zombies, false, None, Default::default())
        .unwrap();
    cumb_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    assert!(has_basic(&cumb_state, &undo));
    assert!(has_powered(&cumb_state, &undo));
}
