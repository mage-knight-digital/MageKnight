//! Integration tests for Lost Legion Walls (#61):
//! - Tile placement & exploration wall population + client projection
//! - Non-discountable +1 wall move surcharge vs. all 6 direct-movement bypasses
//! - Provocation asymmetry & multi-enemy assault isolation
//! - Wall fortification (1x / 2x / 3x), Heroes non-assault exemption, mixed
//!   multi-rampaging challenges, Know Your Prey, Expose, Underground Attack, Unfortified

use mk_data::{
    cards::{
        CARD_DRUIDIC_STAFF, CARD_EXPOSE, CARD_MARCH, CARD_MIST_FORM, CARD_PATH_FINDING,
        CARD_PROMISE, CARD_SONG_OF_WIND, CARD_SPACE_BENDING, CARD_SWIFTNESS,
        CARD_TEMPORAL_PORTAL, CARD_UNDERGROUND_TRAVEL, CARD_WINGS_OF_WIND,
    },
    enemies::{ENEMY_CROSSBOWMEN, ENEMY_GRIM_LEGIONNARIES, ENEMY_GUARDSMEN, ENEMY_PROWLERS},
    enemy_piles::format_enemy_token_id,
    scenarios::{solo_conquest, SCENARIO_SOLO_CONQUEST},
    skills::{SKILL_GOLDYX_FLIGHT, SKILL_WOLFHAWK_KNOW_YOUR_PREY},
    tiles::get_tile_walls,
    units::{UNIT_CATAPULTS, UNIT_HEROES},
};
use mk_engine::{
    action_pipeline::apply_checked_action,
    client_state::to_client_state,
    combat::execute_enter_combat_entries,
    legal_actions::enumerate_legal_actions_with_undo,
    movement::{execute_explore, has_wall_between},
    setup::create_solo_game_with_scenario,
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatType, EnemyColor, Hero, ManaColor, RampagingEnemyType, RoundPhase,
        SiteType, Terrain, TileId, UnitState,
    },
    hex::{HexCoord, HexDirection, HexEdge},
    ids::{CardId, EnemyTokenId, SkillId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    state::{
        GameState, HexEnemy, HexState, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit, Site,
    },
};

const UNIT_INSTANCE_HEROES: &str = "unit_heroes_0";
const UNIT_INSTANCE_CATAPULTS: &str = "unit_catapults_0";

fn plains_hex(coord: HexCoord, tile_id: TileId) -> HexState {
    HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id,
        site: None,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn setup_flat_map(hero: Hero) -> (GameState, UndoStack) {
    let mut state = create_solo_game_with_scenario(42, hero, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    let origin = HexCoord::new(0, 0);
    state.players[0].position = Some(origin);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0].discard.clear();
    state.source.dice.clear();
    state.players[0].move_points = 0;
    state.players[0].influence_points = 0;
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.combat = None;
    state.map.walls.clear();
    state.map.hexes.clear();

    for q in -2..=3 {
        for r in -2..=2 {
            let coord = HexCoord::new(q, r);
            state.map.hexes.insert(coord.key(), plains_hex(coord, TileId::StartingA));
        }
    }

    (state, UndoStack::new())
}

fn give_mana(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn place_rampaging(state: &mut GameState, coord: HexCoord, enemy_id: &str, copy: u32) {
    let hex = state.map.hexes.get_mut(&coord.key()).expect("hex exists");
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)),
        color: EnemyColor::Green,
        is_revealed: true,
    });
}

fn place_keep(state: &mut GameState, coord: HexCoord, defenders: &[(&str, u32, EnemyColor)]) {
    let hex = state.map.hexes.get_mut(&coord.key()).expect("hex exists");
    hex.site = Some(Site {
        site_type: SiteType::Keep,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    for &(enemy_id, copy, color) in defenders {
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)),
            color,
            is_revealed: true,
        });
    }
}

fn add_unit(state: &mut GameState, instance_id: &str, unit_id: &str, level: u8) {
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

fn apply(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    let epoch = state.action_epoch;
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "expected {action:?} to be legal in {:?}",
        legal.actions
    );
    apply_checked_action(state, undo, 0, &action, epoch)
        .expect("checked action should succeed");
}

fn move_cost_for(state: &GameState, undo: &UndoStack, target: HexCoord) -> Option<u32> {
    enumerate_legal_actions_with_undo(state, 0, undo)
        .actions
        .into_iter()
        .find_map(|action| match action {
            LegalAction::Move { target: t, cost } if t == target => Some(cost),
            _ => None,
        })
}

fn set_attack_pools(state: &mut GameState, ranged: u32, siege: u32) {
    let acc = &mut state.players[0].combat_accumulator.attack;
    acc.ranged = ranged;
    acc.ranged_elements.physical = ranged;
    acc.siege = siege;
    acc.siege_elements.physical = siege;
}

fn can_target_enemy_with(
    state: &GameState,
    undo: &UndoStack,
    attack_type: CombatType,
    enemy_instance_id: &str,
) -> bool {
    let mut clone = state.clone();
    match attack_type {
        CombatType::Ranged => set_attack_pools(&mut clone, 20, 0),
        CombatType::Siege => set_attack_pools(&mut clone, 0, 20),
        CombatType::Melee => {
            clone.players[0].combat_accumulator.attack.normal = 20;
            clone.players[0].combat_accumulator.attack.normal_elements.physical = 20;
        }
    }
    let client = to_client_state(&clone, &clone.players[0].id);
    let eligible = client
        .combat
        .as_ref()
        .and_then(|c| c.eligible_attack_targets.as_ref());
    let legal = enumerate_legal_actions_with_undo(&clone, 0, undo);

    // Check targeting legality via DeclareAttackTargets / SubsetSelect with the chosen pool.
    let target_idx = eligible.and_then(|ids| ids.iter().position(|id| id.as_str() == enemy_instance_id));
    let Some(idx) = target_idx else {
        return false;
    };
    let mut trial = clone.clone();
    let mut trial_undo = UndoStack::new();
    let select = LegalAction::SubsetSelect { index: idx };
    if !legal.actions.contains(&select) {
        return false;
    }
    let epoch = trial.action_epoch;
    if apply_checked_action(&mut trial, &mut trial_undo, 0, &select, epoch).is_err() {
        return false;
    }
    let legal_after_select = enumerate_legal_actions_with_undo(&trial, 0, &trial_undo);
    if legal_after_select.actions.contains(&LegalAction::ResolveAttack) {
        return true;
    }
    let confirm = LegalAction::SubsetConfirm;
    if !legal_after_select.actions.contains(&confirm) {
        return false;
    }
    let epoch = trial.action_epoch;
    if apply_checked_action(&mut trial, &mut trial_undo, 0, &confirm, epoch).is_err() {
        return false;
    }
    let legal_after_confirm = enumerate_legal_actions_with_undo(&trial, 0, &trial_undo);
    legal_after_confirm.actions.contains(&LegalAction::ResolveAttack)
}

// =============================================================================
// 1. Tile Exploration & Client Wall Projection
// =============================================================================

#[test]
fn explore_lost_legion_tiles_populates_map_and_client_walls() {
    let mut state = create_solo_game_with_scenario(42, Hero::Arythea, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    state.map.tile_deck.countryside = vec![TileId::Countryside14];
    state.map.tile_deck.core = vec![TileId::Core9];
    state.players[0].position = Some(HexCoord::new(1, 0));
    state.players[0].move_points = 10;

    let cs14_center = HexCoord::new(3, -2);
    let revealed = execute_explore(&mut state, 0, cs14_center).expect("explore Countryside14");
    assert_eq!(revealed, TileId::Countryside14);

    let expected_cs14_wall = HexEdge::new(cs14_center, cs14_center.neighbor(HexDirection::NE));
    assert!(has_wall_between(&state.map, expected_cs14_wall.a, expected_cs14_wall.b));
    assert_eq!(state.map.walls.len(), get_tile_walls(TileId::Countryside14).len());

    // Move near another slot and reveal Core9 (5 walls).
    state.players[0].position = Some(HexCoord::new(0, 1));
    let core9_center = HexCoord::new(2, 1);
    let revealed_core = execute_explore(&mut state, 0, core9_center).expect("explore Core9");
    assert_eq!(revealed_core, TileId::Core9);
    assert_eq!(
        state.map.walls.len(),
        get_tile_walls(TileId::Countryside14).len() + get_tile_walls(TileId::Core9).len()
    );
    for &(local, dir) in get_tile_walls(TileId::Core9) {
        let a = HexCoord::new(core9_center.q + local.q, core9_center.r + local.r);
        let b = a.neighbor(dir);
        assert!(
            has_wall_between(&state.map, a, b),
            "expected Core9 wall between {a} and {b}"
        );
    }

    let client = to_client_state(&state, &state.players[0].id);
    assert_eq!(client.map.walls.len(), state.map.walls.len());
    assert!(client.map.walls.contains(&expected_cs14_wall));
}

// =============================================================================
// 2. Non-Discountable Wall Surcharge vs. All 6 Direct-Movement Bypasses
// =============================================================================

#[test]
fn terrain_discounts_do_not_reduce_wall_move_surcharge() {
    let origin = HexCoord::new(0, 0);
    let east = HexCoord::new(1, 0);

    // Song of Wind powered reduces Plains by -2 (minimum 0): 0 + 1 wall = 1 (not 0).
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_SONG_OF_WIND)];
        give_mana(&mut state, ManaColor::White);

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_SONG_OF_WIND),
                mana_color: Some(BasicManaColor::White),
            },
        );
        // Song of Wind powered offers choice: skip blue lake bonus (index 0 when no blue mana).
        if state.players[0].pending.has_active() {
            apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        }
        assert_eq!(
            move_cost_for(&state, &undo, east),
            Some(1),
            "Song of Wind powered (Plains 0) across wall must still cost 1"
        );
    }

    // Path Finding basic reduces all terrain by -1 (minimum 2): max(2-1, 2) + 1 wall = 3.
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_PATH_FINDING)];
        state.players[0].move_points = 1; // +2 from Path Finding = 3 total

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_PATH_FINDING),
            },
        );
        assert_eq!(
            move_cost_for(&state, &undo, east),
            Some(3),
            "Path Finding basic across wall onto Plains must cost 2 + 1 = 3"
        );
    }

    // Mist Form basic sets all terrain cost to 2: 2 + 1 wall = 3 (not 2).
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_MIST_FORM)];
        give_mana(&mut state, ManaColor::Blue);
        state.players[0].move_points = 3;

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MIST_FORM),
            },
        );
        assert_eq!(
            move_cost_for(&state, &undo, east),
            Some(3),
            "Mist Form basic across wall must still pay +1 wall surcharge (2 + 1 = 3)"
        );
    }
}

#[test]
fn direct_movement_effects_and_space_bending_bypass_wall_surcharge() {
    let origin = HexCoord::new(0, 0);
    let east = HexCoord::new(1, 0);
    let far_east = HexCoord::new(2, 0);

    // 1a. Underground Travel (basic) -> cost 1 across wall, not 2.
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_UNDERGROUND_TRAVEL)];
        give_mana(&mut state, ManaColor::Green);

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_UNDERGROUND_TRAVEL),
            },
        );
        assert_eq!(move_cost_for(&state, &undo, east), Some(1));
    }

    // 1b. Underground Attack (Underground Travel powered) -> cost 1 across wall, not 2.
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_UNDERGROUND_TRAVEL)];
        give_mana(&mut state, ManaColor::Green);
        give_mana(&mut state, ManaColor::Black);
        state.time_of_day = mk_types::enums::TimeOfDay::Night;

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_UNDERGROUND_TRAVEL),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        assert_eq!(move_cost_for(&state, &undo, east), Some(1));
    }

    // 2. Wings of Wind (basic) -> cost 1 across wall, not 2.
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_WINGS_OF_WIND)];
        give_mana(&mut state, ManaColor::White);

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_WINGS_OF_WIND),
            },
        );
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        assert_eq!(move_cost_for(&state, &undo, east), Some(1));
    }

    // 3. Temporal Portal (basic & both powered choices) -> cost 1 across wall, not 2.
    for mode in [None, Some(0usize), Some(1usize)] {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_TEMPORAL_PORTAL)];
        give_mana(&mut state, ManaColor::Blue);

        match mode {
            None => apply(
                &mut state,
                &mut undo,
                LegalAction::PlayCardBasic {
                    hand_index: 0,
                    card_id: CardId::from(CARD_TEMPORAL_PORTAL),
                },
            ),
            Some(choice_index) => {
                apply(
                    &mut state,
                    &mut undo,
                    LegalAction::PlayCardPowered {
                        hand_index: 0,
                        card_id: CardId::from(CARD_TEMPORAL_PORTAL),
                        mana_color: Some(BasicManaColor::Blue),
                    },
                );
                apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index });
            }
        }
        assert_eq!(
            move_cost_for(&state, &undo, east),
            Some(1),
            "Temporal Portal mode {mode:?} must bypass wall surcharge"
        );
    }

    // 4. Goldyx Flight (Choice A = 0 move across wall; Choice B = 2 move across 2 walls).
    {
        let (mut state, _undo) = setup_flat_map(Hero::Goldyx);
        state.map.hexes.clear();
        state.map.hexes.insert(origin.key(), plains_hex(origin, TileId::StartingA));
        state.map.hexes.insert(east.key(), plains_hex(east, TileId::StartingA));
        state.map.hexes.insert(far_east.key(), plains_hex(far_east, TileId::StartingA));
        state.map.walls.insert(HexEdge::new(origin, east));
        state.map.walls.insert(HexEdge::new(east, far_east));
        state.players[0].skills = vec![SkillId::from(SKILL_GOLDYX_FLIGHT)];
        state.players[0].move_points = 2;

        // Choice A: 1 hex across wall costs 0.
        let mut choice_a = state.clone();
        let mut undo_a = UndoStack::new();
        apply(
            &mut choice_a,
            &mut undo_a,
            LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_GOLDYX_FLIGHT),
            },
        );
        apply(&mut choice_a, &mut undo_a, LegalAction::ResolveChoice { choice_index: 0 });
        assert_eq!(choice_a.players[0].position, Some(east));
        assert_eq!(choice_a.players[0].move_points, 2, "Flight Choice A across wall costs 0");

        // Choice B: 2 hexes across walls costs 2 (not 3 or 4).
        let mut choice_b = state.clone();
        let mut undo_b = UndoStack::new();
        apply(
            &mut choice_b,
            &mut undo_b,
            LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_GOLDYX_FLIGHT),
            },
        );
        apply(&mut choice_b, &mut undo_b, LegalAction::ResolveChoice { choice_index: 1 });
        assert_eq!(choice_b.players[0].position, Some(far_east));
        assert_eq!(choice_b.players[0].move_points, 0, "Flight Choice B across walls costs 2");
    }

    // 5a. Druidic Staff basic (discard white card) -> safe-space jump across wall at 0 move cost.
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![
            CardId::from(CARD_DRUIDIC_STAFF),
            CardId::from(CARD_SWIFTNESS), // white card
        ];

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_DRUIDIC_STAFF),
            },
        );
        // Resolve DiscardThenContinue if presented.
        if matches!(
            &state.players[0].pending.active,
            Some(mk_types::pending::ActivePending::Choice(c))
                if matches!(c.resolution, mk_types::pending::ChoiceResolution::DiscardThenContinue { .. })
        ) {
            apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        }
        let east_idx = match &state.players[0].pending.active {
            Some(mk_types::pending::ActivePending::Choice(c)) => match &c.resolution {
                mk_types::pending::ChoiceResolution::FlightDestination { options } => {
                    let opt = options.iter().position(|o| o.coord == east).expect("east must be reachable");
                    assert_eq!(options[opt].move_cost, 0);
                    opt
                }
                other => panic!("expected FlightDestination, got {other:?}"),
            },
            other => panic!("expected FlightDestination pending, got {other:?}"),
        };
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: east_idx });
        assert_eq!(state.players[0].position, Some(east));
        assert_eq!(state.players[0].move_points, 0);
    }

    // 5b. Druidic Staff powered (White+Blue) -> safe-space jump across wall at 0 move cost, then 2 same-color crystals.
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].hand = vec![CardId::from(CARD_DRUIDIC_STAFF)];

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_DRUIDIC_STAFF),
                mana_color: None,
            },
        );
        // Option 0 = White+Blue.
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        let east_idx = match &state.players[0].pending.active {
            Some(mk_types::pending::ActivePending::Choice(c)) => match &c.resolution {
                mk_types::pending::ChoiceResolution::FlightDestination { options } => {
                    let opt = options.iter().position(|o| o.coord == east).expect("east must be reachable");
                    assert_eq!(options[opt].move_cost, 0);
                    opt
                }
                other => panic!("expected FlightDestination, got {other:?}"),
            },
            other => panic!("expected FlightDestination pending, got {other:?}"),
        };
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: east_idx });
        assert_eq!(state.players[0].position, Some(east));
        assert_eq!(state.players[0].move_points, 0);
        // Choose Red (option 0) -> 2 Red crystals.
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].crystals.red, 2);
        assert!(!state.players[0].pending.has_active());
    }

    // 6. Space Bending basic -> both distance 1 across wall and distance 2 pay 0 wall surcharge.
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.map.walls.insert(HexEdge::new(east, far_east));
        state.players[0].hand = vec![CardId::from(CARD_SPACE_BENDING)];
        give_mana(&mut state, ManaColor::Blue);
        state.players[0].move_points = 5;

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_SPACE_BENDING),
            },
        );
        assert_eq!(move_cost_for(&state, &undo, east), Some(2));
        assert_eq!(move_cost_for(&state, &undo, far_east), Some(2));
    }
}

// =============================================================================
// 3. Provocation Asymmetry & Multi-Enemy Assault Isolation
// =============================================================================

#[test]
fn wall_provocation_asymmetry_and_assault_isolation() {
    let origin = HexCoord::new(0, 0);
    let east = HexCoord::new(1, 0);
    let ne_orc = HexCoord::new(1, -1); // common neighbor of (0,0) and (1,0)

    // Case A: Starting adjacent behind a wall from Orc, moving to space NOT walled from Orc -> provokes!
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        place_rampaging(&mut state, ne_orc, ENEMY_PROWLERS, 1);
        state.map.walls.insert(HexEdge::new(origin, ne_orc));
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target: east, cost: 2 });
        let combat = state.combat.as_ref().expect("moving to unwalled adjacent space must provoke");
        assert!(!combat.is_wall_fortified);
        assert!(!combat.is_at_fortified_site);
    }

    // Case B: Moving to space separated from Orc by a wall -> does NOT provoke!
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        place_rampaging(&mut state, ne_orc, ENEMY_PROWLERS, 1);
        state.map.walls.insert(HexEdge::new(east, ne_orc));
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target: east, cost: 2 });
        assert!(state.combat.is_none(), "rampaging enemy must not provoke across a wall");
    }

    // Case C: Assault Keep across wall while also provoking a non-walled rampager:
    // Keep garrison (is_required_for_conquest=true) gets 2x (Site+Wall),
    // provoked rampager (is_required_for_conquest=false) gets 0x (Ranged allowed!).
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        place_keep(&mut state, east, &[(ENEMY_CROSSBOWMEN, 1, EnemyColor::Gray)]);
        place_rampaging(&mut state, ne_orc, ENEMY_PROWLERS, 1);
        state.map.walls.insert(HexEdge::new(origin, east));
        state.players[0].move_points = 4;

        // Cost is Plains (2) + Wall (1) = 3.
        apply(&mut state, &mut undo, LegalAction::Move { target: east, cost: 3 });

        let combat = state.combat.as_ref().expect("assault + provocation combat");
        assert!(combat.is_at_fortified_site);
        assert!(combat.is_wall_fortified);
        assert_eq!(combat.enemies.len(), 2);

        let keep_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_CROSSBOWMEN)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        let orc_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_PROWLERS)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();

        // Garrison is Double-fortified (site + wall): neither Ranged nor Siege allowed.
        assert!(!can_target_enemy_with(&state, &undo, CombatType::Ranged, &keep_id));
        assert!(!can_target_enemy_with(&state, &undo, CombatType::Siege, &keep_id));
        // Provoked rampager is Unfortified (0x): Ranged IS allowed.
        assert!(can_target_enemy_with(&state, &undo, CombatType::Ranged, &orc_id));

        let client = to_client_state(&state, &state.players[0].id);
        let client_combat = client.combat.as_ref().unwrap();
        assert!(client_combat.is_at_fortified_site);
        assert!(client_combat.is_wall_fortified);
    }
}

// =============================================================================
// 4. Wall Rampaging Challenge, Heroes Non-Assault Exemption & Mixed Challenges
// =============================================================================

#[test]
fn rampaging_challenge_across_wall_fortifies_without_triggering_heroes_assault_gate() {
    let origin = HexCoord::new(0, 0);
    let east = HexCoord::new(1, 0);
    let (mut state, mut undo) = setup_flat_map(Hero::Arythea);

    place_rampaging(&mut state, east, ENEMY_PROWLERS, 1);
    state.map.walls.insert(HexEdge::new(origin, east));
    add_unit(&mut state, UNIT_INSTANCE_HEROES, UNIT_HEROES, 3);
    add_unit(&mut state, UNIT_INSTANCE_CATAPULTS, UNIT_CATAPULTS, 3);
    state.players[0].influence_points = 0;

    apply(&mut state, &mut undo, LegalAction::ChallengeRampaging { hex: east });

    let combat = state.combat.as_ref().expect("in combat after challenge");
    assert!(combat.is_wall_fortified);
    assert!(!combat.is_at_fortified_site);
    let enemy_id = combat.enemies[0].instance_id.as_str().to_string();

    // Fortification::Single: Ranged blocked, Siege allowed.
    assert!(!can_target_enemy_with(&state, &undo, CombatType::Ranged, &enemy_id));
    assert!(can_target_enemy_with(&state, &undo, CombatType::Siege, &enemy_id));

    // Client combat state exposes is_wall_fortified without marking fortified site.
    let client_combat = to_client_state(&state, &state.players[0].id).combat.unwrap();
    assert!(client_combat.is_wall_fortified);
    assert!(!client_combat.is_at_fortified_site);

    // Move to Attack phase: Heroes unit activates with 0 Influence (NOT a fortified-site assault!).
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // -> Block
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // -> AssignDamage
    apply(
        &mut state,
        &mut undo,
        LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
    );
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // -> Attack

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::PayHeroesAssaultInfluence),
        "Challenging a rampaging enemy across a wall must NOT trigger Heroes 2-Influence assault gate"
    );
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, .. }
                if unit_instance_id.as_str() == UNIT_INSTANCE_HEROES
        )),
        "Heroes unit should be directly activatable with 0 Influence in a walled rampaging challenge"
    );
}

#[test]
fn mixed_multi_rampaging_challenge_isolates_walled_vs_unwalled_enemies() {
    let origin = HexCoord::new(0, 0);
    let walled_hex = HexCoord::new(1, 0);
    let open_hex = HexCoord::new(0, 1);
    let (mut state, mut undo) = setup_flat_map(Hero::Arythea);

    place_rampaging(&mut state, walled_hex, ENEMY_PROWLERS, 1);
    place_rampaging(&mut state, open_hex, ENEMY_CROSSBOWMEN, 1);
    state.map.walls.insert(HexEdge::new(origin, walled_hex));

    apply(&mut state, &mut undo, LegalAction::ChallengeRampaging { hex: walled_hex });
    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: open_hex });

    let combat = state.combat.as_ref().expect("mixed challenge combat");
    assert!(combat.is_wall_fortified);
    assert!(!combat.is_at_fortified_site);
    assert_eq!(combat.enemies.len(), 2);

    let walled_id = combat
        .enemies
        .iter()
        .find(|e| e.enemy_id.as_str() == ENEMY_PROWLERS)
        .unwrap()
        .instance_id
        .as_str()
        .to_string();
    let open_id = combat
        .enemies
        .iter()
        .find(|e| e.enemy_id.as_str() == ENEMY_CROSSBOWMEN)
        .unwrap()
        .instance_id
        .as_str()
        .to_string();

    // Walled enemy is 1x fortified (Ranged blocked, Siege allowed); unwalled enemy is 0x (Ranged allowed).
    assert!(!can_target_enemy_with(&state, &undo, CombatType::Ranged, &walled_id));
    assert!(can_target_enemy_with(&state, &undo, CombatType::Siege, &walled_id));
    assert!(can_target_enemy_with(&state, &undo, CombatType::Ranged, &open_id));
}

// =============================================================================
// 5. Triple Fortification, Know Your Prey, Expose, Underground Attack, Unfortified
// =============================================================================

#[test]
fn triple_fortification_know_your_prey_expose_underground_attack_and_unfortified() {
    let origin = HexCoord::new(0, 0);
    let keep_hex = HexCoord::new(1, 0);

    // Subcase A: Keep across wall with printed-Fortified Guardsmen => Triple fortification (3x).
    // - Initially neither Ranged nor Siege hits Guardsmen.
    // - Know Your Prey strips only printed Fortified (3x -> 2x): Siege STILL blocked!
    // - Expose clears all fortifications (3x -> 0x): Ranged IS allowed!
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Wolfhawk);
        place_keep(&mut state, keep_hex, &[(ENEMY_GUARDSMEN, 1, EnemyColor::Gray)]);
        state.map.walls.insert(HexEdge::new(origin, keep_hex));
        state.players[0].move_points = 3;
        state.players[0].skills = vec![SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY)];
        state.players[0].hand = vec![CardId::from(CARD_EXPOSE), CardId::from(CARD_PROMISE)];
        give_mana(&mut state, ManaColor::White);

        apply(&mut state, &mut undo, LegalAction::Move { target: keep_hex, cost: 3 });

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.is_at_fortified_site);
        assert!(combat.is_wall_fortified);
        let guards_id = combat.enemies[0].instance_id.as_str().to_string();

        // 3x: neither Ranged nor Siege allowed.
        assert!(!can_target_enemy_with(&state, &undo, CombatType::Ranged, &guards_id));
        assert!(!can_target_enemy_with(&state, &undo, CombatType::Siege, &guards_id));

        // Branch 1: Know Your Prey strips printed Fortified -> drops 3x to 2x (Siege STILL blocked).
        {
            let mut kyp_state = state.clone();
            let mut kyp_undo = UndoStack::new();
            apply(
                &mut kyp_state,
                &mut kyp_undo,
                LegalAction::UseSkill {
                    skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY),
                },
            );
            // Guardsmen only has one strippable property (Fortified), or resolve choice if prompted.
            while kyp_state.players[0].pending.has_active() {
                apply(&mut kyp_state, &mut kyp_undo, LegalAction::ResolveChoice { choice_index: 0 });
            }
            assert!(
                !can_target_enemy_with(&kyp_state, &kyp_undo, CombatType::Siege, &guards_id),
                "Know Your Prey drops 3x -> 2x (site + wall), so Siege must remain blocked"
            );
        }

        // Branch 2: Expose basic clears all fortifications (3x -> 0x): Ranged IS allowed!
        {
            let mut expose_state = state.clone();
            let mut expose_undo = UndoStack::new();
            apply(
                &mut expose_state,
                &mut expose_undo,
                LegalAction::PlayCardBasic {
                    hand_index: 0,
                    card_id: CardId::from(CARD_EXPOSE),
                },
            );
            while expose_state.players[0].pending.has_active() {
                apply(&mut expose_state, &mut expose_undo, LegalAction::ResolveChoice { choice_index: 0 });
            }
            assert!(
                can_target_enemy_with(&expose_state, &expose_undo, CombatType::Ranged, &guards_id),
                "Expose must strip printed + site + wall (3x -> None) allowing Ranged"
            );
        }
    }

    // Subcase B: Underground Attack (Underground Travel powered) across wall into Keep:
    // - Pays 1 Move (0 wall surcharge)
    // - Suppresses site + wall (IgnoreFortification):
    //   - Guardsmen (printed Fortified): 3x -> 1x (Siege allowed, Ranged blocked)
    //   - Crossbowmen (no printed Fortified): 2x -> 0x (Ranged allowed)
    {
        let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
        place_keep(
            &mut state,
            keep_hex,
            &[
                (ENEMY_GUARDSMEN, 1, EnemyColor::Gray),
                (ENEMY_CROSSBOWMEN, 1, EnemyColor::Gray),
            ],
        );
        state.map.walls.insert(HexEdge::new(origin, keep_hex));
        state.players[0].hand = vec![CardId::from(CARD_UNDERGROUND_TRAVEL), CardId::from(CARD_MARCH)];
        give_mana(&mut state, ManaColor::Green);
        give_mana(&mut state, ManaColor::Black);
        state.time_of_day = mk_types::enums::TimeOfDay::Night;

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_UNDERGROUND_TRAVEL),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        // Move into Keep across wall for cost 1 (wall bypassed).
        apply(&mut state, &mut undo, LegalAction::Move { target: keep_hex, cost: 1 });

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.is_at_fortified_site);
        assert!(combat.is_wall_fortified);

        let guards_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_GUARDSMEN)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        let xbow_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_CROSSBOWMEN)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();

        assert!(
            !can_target_enemy_with(&state, &undo, CombatType::Ranged, &guards_id),
            "Underground Attack keeps printed Fortified (3x -> 1x), blocking Ranged"
        );
        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Siege, &guards_id),
            "Underground Attack suppresses site + wall (3x -> 1x), allowing Siege"
        );
        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &xbow_id),
            "Underground Attack suppresses site + wall (2x -> 0x) on non-Fortified defender"
        );
    }

    // Subcase C: Unfortified enemy (Grim Legionnaries) across a wall has Fortification::None.
    {
        let (mut state, undo) = setup_flat_map(Hero::Arythea);
        let grim_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_GRIM_LEGIONNARIES, 1));
        execute_enter_combat_entries(
            &mut state,
            0,
            &[mk_engine::combat::CombatEnemyEntry::encounter_only(grim_tok, true)],
            true,
            Some(keep_hex),
            mk_engine::combat::EnterCombatOptions {
                is_wall_fortified: true,
                assault_origin: Some(origin),
                ..Default::default()
            },
        )
        .unwrap();
        let grim_id = state.combat.as_ref().unwrap().enemies[0]
            .instance_id
            .as_str()
            .to_string();
        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &grim_id),
            "Unfortified enemy across a wall at a fortified site must remain Ranged-hittable"
        );
    }
}

#[test]
fn unwalled_site_assault_with_optional_walled_rampager_isolates_site_and_wall() {
    // Mirrors unrotated Countryside 13 geometry:
    // SW (-1, 1) -> CENTER (0, 0) Keep (no wall), with NE (1, -1) rampaging Orc behind a wall
    // from CENTER and E (1, 0) rampaging Orc without a wall from CENTER.
    let sw = HexCoord::new(-1, 1);
    let center = HexCoord::new(0, 0);
    let ne_walled = HexCoord::new(1, -1);
    let e_open = HexCoord::new(1, 0);

    let (mut state, mut undo) = setup_flat_map(Hero::Arythea);
    state.players[0].position = Some(sw);
    state.players[0].move_points = 4;
    place_keep(&mut state, center, &[(ENEMY_CROSSBOWMEN, 1, EnemyColor::Gray)]);
    place_rampaging(&mut state, ne_walled, ENEMY_PROWLERS, 1);
    place_rampaging(&mut state, e_open, ENEMY_PROWLERS, 2);
    state.map.walls.insert(HexEdge::new(center, ne_walled));

    // Move SW -> CENTER (no wall crossed; neither NE nor E is adjacent to SW, so neither provokes).
    apply(&mut state, &mut undo, LegalAction::Move { target: center, cost: 2 });
    // Voluntarily add both adjacent rampagers (one behind a wall, one open).
    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: ne_walled });
    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: e_open });

    let combat = state.combat.as_ref().expect("in assault + optional rampaging combat");
    assert!(combat.is_at_fortified_site);
    assert!(combat.is_wall_fortified);
    assert_eq!(combat.enemies.len(), 3);

    let garrison_id = combat.enemies[0].instance_id.as_str().to_string();
    let walled_orc_id = combat.enemies[1].instance_id.as_str().to_string();
    let open_orc_id = combat.enemies[2].instance_id.as_str().to_string();

    // Garrison: Site-only (1x) -> Ranged blocked, Siege allowed (NOT double-fortified).
    assert!(!can_target_enemy_with(&state, &undo, CombatType::Ranged, &garrison_id));
    assert!(can_target_enemy_with(&state, &undo, CombatType::Siege, &garrison_id));

    // Optional walled Orc: Wall-only (1x) -> Ranged blocked, Siege allowed.
    assert!(!can_target_enemy_with(&state, &undo, CombatType::Ranged, &walled_orc_id));
    assert!(can_target_enemy_with(&state, &undo, CombatType::Siege, &walled_orc_id));

    // Optional open Orc: Unfortified (0x) -> Ranged allowed.
    assert!(can_target_enemy_with(&state, &undo, CombatType::Ranged, &open_orc_id));
}
