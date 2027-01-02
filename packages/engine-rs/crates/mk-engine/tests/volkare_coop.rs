//! Integration tests for Volkare Cooperative Combat — Assault & Defense (#491).

use mk_data::{
    cards::{
        CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_UNDERGROUND_TRAVEL, CARD_WOUND,
    },
    enemies::{
        ENEMY_DIGGERS, ENEMY_FIRE_DRAGON, ENEMY_GUARDSMEN, ENEMY_ORC_TRACKER, ENEMY_PROWLERS,
    },
    enemy_piles::format_enemy_token_id,
    scenarios::{full_cooperation_2p, SCENARIO_FULL_COOPERATION_2P},
    skills::SKILL_GOLDYX_FLIGHT,
    tactics::TACTIC_MANA_STEAL,
};
use mk_engine::{
    action_pipeline::{apply_checked_action, apply_legal_action},
    client_state::to_client_state,
    legal_actions::{
        active_player_id, enumerate_legal_actions, enumerate_legal_actions_with_undo,
        interactive_player_id,
    },
    setup::create_multiplayer_game,
    undo::UndoStack,
    volkare::spawn_volkare,
    volkare_army::create_volkare_army,
    volkare_coop::{
        apply_propose_volkare_coop, generate_volkare_distributions,
        initiate_volkare_cooperative_defense, split_volkare_army_by_group,
        VolkareCoopDefenseOptions, MAX_ENUMERATED_DISTRIBUTIONS,
    },
};
use mk_types::{
    enums::{
        BasicManaColor, CombatContext, CombatPhase, EnemyColor, Hero, ManaColor,
        RampagingEnemyType, RoundPhase, SidewaysAs, SiteType, Terrain, TileId,
    },
    hex::{HexCoord, HexEdge},
    ids::{CardId, EnemyTokenId, SkillId, SourceDieId, TacticId},
    legal_action::{LegalAction, VolkareAttackDecision},
    pending::{ActivePending, PendingTacticDecision},
    state::{
        CombatEnemyOrigin, GameState, HexEnemy, HexState, PlayerFlags, Site, SourceDie,
        VolkareArmyState, VolkareCoopDistributionEntry, VolkareCoopMode, VolkareCoopPhase,
        VolkareMovementMode,
    },
};

const DIE_RED_0: &str = "source_red_0";
const DIE_BLUE_1: &str = "source_blue_1";
const DIE_GREEN_2: &str = "source_green_2";

fn make_hex(coord: HexCoord, terrain: Terrain, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id: TileId::StartingA,
        site,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn make_site(site_type: SiteType, is_conquered: bool) -> Site {
    Site {
        site_type,
        owner: None,
        is_conquered,
        is_burned: false,
        is_secret: false,
        city_color: (site_type == SiteType::City).then_some(BasicManaColor::Blue),
        mine_color: None,
        deep_mine_colors: None,
    }
}

fn hex_enemy(enemy_id: &str, copy: u32, color: EnemyColor, is_revealed: bool) -> HexEnemy {
    HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)),
        color,
        is_revealed,
    }
}

fn make_source_die(id: &str, color: ManaColor) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    }
}

fn setup_coop_flat_map(heroes: &[Hero], volkare_coord: HexCoord) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        heroes,
        full_cooperation_2p(),
        SCENARIO_FULL_COOPERATION_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.dummy_player = None;
    state.dummy_player_tactic = None;
    state.current_player_index = 0;
    state.combat = None;
    state.map.walls.clear();
    state.map.hexes.clear();
    for q in -3..=4 {
        for r in -3..=3 {
            let coord = HexCoord::new(q, r);
            state
                .map
                .hexes
                .insert(coord.key(), make_hex(coord, Terrain::Plains, None));
        }
    }
    for player in &mut state.players {
        player.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        player.deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        player.discard.clear();
        player.move_points = 0;
        player.influence_points = 0;
        player.reputation = 0;
        player.flags = PlayerFlags::empty();
    }
    state.source.dice = vec![
        make_source_die(DIE_RED_0, ManaColor::Red),
        make_source_die(DIE_BLUE_1, ManaColor::Blue),
        make_source_die(DIE_GREEN_2, ManaColor::Green),
    ];
    spawn_volkare(&mut state, Some(volkare_coord), VolkareMovementMode::Static);
    (state, UndoStack::new())
}

fn standard_four_troop_army() -> VolkareArmyState {
    VolkareArmyState {
        level: 4,
        tokens: vec![
            hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::White, false),
            hex_enemy(ENEMY_DIGGERS, 1, EnemyColor::Red, false),
            hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false),
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false),
        ],
    }
}

fn checked(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap();
}

fn finish_combat_leg(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    while state.combat.is_some() {
        let epoch = state.action_epoch;
        apply_legal_action(state, undo, player_idx, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
}

fn defeat_all_volkare_troops_in_combat(state: &mut GameState) {
    let combat = state.combat.as_mut().expect("combat active");
    for enemy in &mut combat.enemies {
        if enemy.is_volkare_troop() {
            enemy.is_defeated = true;
        }
    }
}

fn assert_eq_dist(a: &[VolkareCoopDistributionEntry], b: &[VolkareCoopDistributionEntry]) {
    assert_eq!(a, b);
}

#[test]
fn volkare_coop_elite_common_split_and_random_assignment() {
    let volkare_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.volkare.as_mut().unwrap().army = Some(standard_four_troop_army());

    let (elite, common) =
        split_volkare_army_by_group(&state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens);
    assert_eq!(elite.len(), 2);
    assert_eq!(common.len(), 2);

    // Rejects mismatched totals.
    let bad_total = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 0,
            common_count: 1,
        },
    ];
    assert!(apply_propose_volkare_coop(&mut state, 0, &[1], &bad_total, &mut undo).is_err());

    // Rejects 0-token Assault entry.
    let zero_assault = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 2,
            common_count: 2,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 0,
            common_count: 0,
        },
    ];
    assert!(apply_propose_volkare_coop(&mut state, 0, &[1], &zero_assault, &mut undo).is_err());

    // Valid Assault split -> deterministic shuffle + reveal all + single die roll.
    let valid = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 1,
            common_count: 1,
        },
    ];
    let mut state_clone = state.clone();
    let mut undo_clone = UndoStack::new();

    let propose = LegalAction::ProposeVolkareCoop {
        invited_player_idxs: vec![1],
        distribution: valid.clone(),
    };
    checked(&mut state, &mut undo, 0, &propose);
    checked(&mut state_clone, &mut undo_clone, 0, &propose);

    // Modal gate routes interactive player to invitee 1.
    assert_eq!(
        interactive_player_id(&state).map(|id| id.as_str()),
        Some(state.players[1].id.as_str())
    );
    assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens.iter().all(|t| !t.is_revealed));

    let accept = LegalAction::RespondToVolkareCoop { accept: true };
    checked(&mut state, &mut undo, 1, &accept);
    checked(&mut state_clone, &mut undo_clone, 1, &accept);

    let coop = state.pending_volkare_coop.as_ref().unwrap();
    let coop_clone = state_clone.pending_volkare_coop.as_ref().unwrap();
    assert_eq!(coop.phase, VolkareCoopPhase::PreMove);
    assert_eq!(coop.shared_die_color, coop_clone.shared_die_color);
    assert!(coop.shared_die_color.is_some());
    assert_eq!(state.volkare.as_ref().unwrap().mana_die, coop.shared_die_color.unwrap());
    assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens.iter().all(|t| t.is_revealed));
    assert_eq!(coop.participants[0].assigned_troop_ids, coop_clone.participants[0].assigned_troop_ids);
    assert_eq!(coop.participants[1].assigned_troop_ids, coop_clone.participants[1].assigned_troop_ids);

    // Every participant got 1 elite and 1 common, disjoint, covering all 4 tokens.
    let p0_ids = &coop.participants[0].assigned_troop_ids;
    let p1_ids = &coop.participants[1].assigned_troop_ids;
    assert_eq!(p0_ids.iter().filter(|id| elite.contains(id)).count(), 1);
    assert_eq!(p0_ids.iter().filter(|id| common.contains(id)).count(), 1);
    assert_eq!(p1_ids.iter().filter(|id| elite.contains(id)).count(), 1);
    assert_eq!(p1_ids.iter().filter(|id| common.contains(id)).count(), 1);
    assert!(p0_ids.iter().all(|id| !p1_ids.contains(id)));

    // Proposer does NOT flip Round Order token; invitee DOES.
    assert!(!state.players[0].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(state.players[1].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));

    // Client projection exposes revealed troops & shared die.
    let client = to_client_state(&state, &state.players[0].id);
    let client_coop = client.pending_volkare_coop.as_ref().unwrap();
    assert_eq!(client_coop.shared_die_color, coop.shared_die_color);
    assert_eq!(client_coop.participants.len(), 2);
    assert_eq!(client_coop.participants[0].assigned_troop_token_ids.len(), 2);
}

#[test]
fn volkare_coop_assault_sequential_round_order_fortification_and_provocation() {
    let volkare_coord = HexCoord::new(1, 0);
    let p0_origin = HexCoord::new(0, 0);
    let p1_origin = HexCoord::new(2, -1);
    let p2_origin = HexCoord::new(2, 0);
    let shared_rampager = HexCoord::new(1, -1); // Adjacent to p0_origin (0,0), p1_origin (2,-1), and volkare_coord (1,0)

    let (mut state, mut undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak, Hero::Arythea], volkare_coord);
    // Cyclic Round Order: [P2, P0, P1]; P0 proposes -> execution order must be [P0, P1, P2].
    state.turn_order = vec![
        state.players[2].id.clone(),
        state.players[0].id.clone(),
        state.players[1].id.clone(),
    ];
    state.current_player_index = 1;
    state.players[0].position = Some(p0_origin);
    state.players[1].position = Some(p1_origin);
    state.players[2].position = Some(p2_origin);
    state.players[0].turn_move_history = vec![p0_origin];
    state.players[1].turn_move_history = vec![p1_origin];
    state.players[2].turn_move_history = vec![p2_origin];

    // Place a wall ONLY on P0's entry edge (0,0) <-> (1,0).
    state.map.walls.insert(HexEdge::new(p0_origin, volkare_coord));

    // Place shared rampaging Orc Marauder adjacent to both P0->volkare and P1->volkare.
    let ramp = state.map.hexes.get_mut(&shared_rampager.key()).unwrap();
    ramp.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    ramp.enemies
        .push(hex_enemy(ENEMY_ORC_TRACKER, 9, EnemyColor::Green, true));

    // Attach 3-token army (1 per participant).
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 4,
        tokens: vec![
            hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::White, false),
            hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false),
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false),
        ],
    });

    // Propose & accept.
    let dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 0,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 0,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 2,
            elite_count: 0,
            common_count: 1,
        },
    ];
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ProposeVolkareCoop {
            invited_player_idxs: vec![1, 2],
            distribution: dist,
        },
    );
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );
    checked(
        &mut state,
        &mut undo,
        2,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );

    let order: Vec<usize> = state
        .pending_volkare_coop
        .as_ref()
        .unwrap()
        .participants
        .iter()
        .map(|p| p.player_idx)
        .collect();
    assert_eq!(order, vec![0, 1, 2]);
    let shared_die = state.pending_volkare_coop.as_ref().unwrap().shared_die_color.unwrap();

    // P0 has HAS_TAKEN_ACTION_THIS_TURN set, yet PreMove MUST still enumerate Move onto Volkare.
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    state.players[0].move_points = 5;
    state.players[0].used_die_ids.push(SourceDieId::from(DIE_RED_0));
    let p0_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let p0_move = p0_legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == volkare_coord))
        .expect("P0 must be able to Move onto Volkare in PreMove despite HAS_TAKEN_ACTION_THIS_TURN")
        .clone();
    checked(&mut state, &mut undo, 0, &p0_move);

    // P0 faces wall fortification AND the shared rampager, with shared_die.
    {
        let c0 = state.combat.as_ref().unwrap();
        assert_eq!(c0.combat_context, CombatContext::Volkare);
        assert!(c0.is_wall_fortified);
        let volkare_personal = c0.enemies.iter().find(|e| e.is_volkare()).unwrap();
        assert_eq!(
            volkare_personal.origin,
            CombatEnemyOrigin::VolkarePersonal { die_color: shared_die }
        );
        assert!(c0.enemies.iter().any(|e| matches!(
            e.origin,
            CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == shared_rampager
        )));
    }
    // P0 intentionally FAILS to kill the rampager (and finishes leg).
    finish_combat_leg(&mut state, &mut undo, 0);

    // Held Source die MUST still be retained across legs until Step 8!
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED_0)]);
    assert_eq!(
        active_player_id(&state).map(|id| id.as_str()),
        Some(state.players[1].id.as_str())
    );

    // P1 moves in without crossing a wall -> NOT wall fortified, and does NOT fight shared_rampager
    // even though P0 failed to kill it!
    state.players[1].move_points = 5;
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let p1_move = p1_legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == volkare_coord))
        .expect("P1 must be able to Move onto Volkare in PreMove even with P0 on hex and claimed rampager")
        .clone();
    checked(&mut state, &mut undo, 1, &p1_move);
    {
        let c1 = state.combat.as_ref().unwrap();
        assert!(!c1.is_wall_fortified);
        let volkare_personal = c1.enemies.iter().find(|e| e.is_volkare()).unwrap();
        assert_eq!(
            volkare_personal.origin,
            CombatEnemyOrigin::VolkarePersonal { die_color: shared_die }
        );
        assert!(!c1.enemies.iter().any(|e| matches!(
            e.origin,
            CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == shared_rampager
        )));
    }
    finish_combat_leg(&mut state, &mut undo, 1);

    // P2 checks Underground Attack (IgnoreFortification) only affects P2's own leg.
    state.players[2].hand.push(CardId::from(CARD_UNDERGROUND_TRAVEL));
    state.players[2].move_points = 5;
    let ug_idx = state.players[2]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_UNDERGROUND_TRAVEL)
        .unwrap();
    // Place a wall on P2's edge too, then activate Underground Attack.
    state.map.walls.insert(HexEdge::new(p2_origin, volkare_coord));
    state.time_of_day = mk_types::enums::TimeOfDay::Night;
    state.players[2].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Green,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[2].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let p2_epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        2,
        &LegalAction::PlayCardPowered {
            hand_index: ug_idx,
            card_id: CardId::from(CARD_UNDERGROUND_TRAVEL),
            mana_color: Some(BasicManaColor::Green),
        },
        p2_epoch,
    )
    .unwrap();
    // Resolve ManaSourceSelect when the Source also holds a matching green die.
    if state.players[2].pending.has_active() {
        checked(
            &mut state,
            &mut undo,
            2,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }
    let p2_legal = enumerate_legal_actions_with_undo(&state, 2, &undo);
    let p2_move = p2_legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == volkare_coord))
        .expect("P2 must be able to Move onto Volkare after Underground Attack")
        .clone();
    assert_eq!(
        p2_move,
        LegalAction::Move {
            target: volkare_coord,
            cost: 1,
        }
    );
    checked(&mut state, &mut undo, 2, &p2_move);
    {
        let p2_id = &state.players[2].id;
        assert!(state.active_modifiers.iter().any(|m| {
            m.created_by_player_id == *p2_id
                && matches!(
                    m.effect,
                    mk_types::modifier::ModifierEffect::RuleOverride {
                        rule: mk_types::modifier::RuleOverride::IgnoreFortification
                    }
                )
        }));
    }
    finish_combat_leg(&mut state, &mut undo, 2);

    // Step 8 started; P0's held die stays held until P0 finishes Step 8 EndTurn.
    assert!(state.pending_cooperative_assault_end_turn.is_some());
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED_0)]);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.players[0].used_die_ids.is_empty());
}

#[test]
fn volkare_coop_assault_partial_success_withdraws_all_while_full_success_advances_proposer_only() {
    let volkare_coord = HexCoord::new(1, 0);
    let p0_origin = HexCoord::new(0, 0);
    let p1_origin = HexCoord::new(2, 0);

    // Case A: P0 defeats their portion, P1 fails -> defeated tokens removed, BOTH withdraw!
    // Leave BOTH players' turn_move_history empty (real invitee state after end_turn cleanup)
    // to verify record_move_step records origin -> volkare_coord so withdrawal pops cleanly.
    let (mut partial, mut undo) = setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    partial.players[0].position = Some(p0_origin);
    partial.players[1].position = Some(p1_origin);
    partial.players[0].turn_move_history.clear();
    partial.players[1].turn_move_history.clear();
    partial.volkare.as_mut().unwrap().army = Some(standard_four_troop_army());

    let dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 1,
            common_count: 1,
        },
    ];
    apply_propose_volkare_coop(&mut partial, 0, &[1], &dist, &mut undo).unwrap();
    let e = partial.action_epoch;
    apply_legal_action(&mut partial, &mut undo, 1, &LegalAction::RespondToVolkareCoop { accept: true }, e).unwrap();

    partial.players[0].move_points = 5;
    let e = partial.action_epoch;
    apply_legal_action(&mut partial, &mut undo, 0, &LegalAction::Move { target: volkare_coord, cost: 2 }, e).unwrap();
    defeat_all_volkare_troops_in_combat(&mut partial);
    finish_combat_leg(&mut partial, &mut undo, 0);

    partial.players[1].move_points = 5;
    let e = partial.action_epoch;
    apply_legal_action(&mut partial, &mut undo, 1, &LegalAction::Move { target: volkare_coord, cost: 2 }, e).unwrap();
    // P1 does NOT defeat their troops.
    finish_combat_leg(&mut partial, &mut undo, 1);

    assert!(!partial.volkare.as_ref().unwrap().is_defeated);
    assert_eq!(partial.volkare.as_ref().unwrap().army.as_ref().unwrap().remaining_count(), 2);
    assert_eq!(partial.players[0].position, Some(p0_origin));
    assert_eq!(partial.players[1].position, Some(p1_origin));
    assert_eq!(partial.players[0].turn_move_history, vec![p0_origin]);
    assert_eq!(partial.players[1].turn_move_history, vec![p1_origin]);
    let outcome = partial.last_volkare_coop_outcome.as_ref().unwrap();
    assert!(outcome.agreement_reached);
    assert!(!outcome.all_succeeded);
    assert!(!outcome.volkare_army_defeated);
    assert_eq!(outcome.troops_defeated.len(), 2);

    // Case B: ALL succeed -> Volkare defeated, proposer stays on volkare_coord, P1 withdraws!
    let (mut full, mut undo_full) = setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    full.players[0].position = Some(p0_origin);
    full.players[1].position = Some(p1_origin);
    full.players[0].turn_move_history = vec![p0_origin];
    full.players[1].turn_move_history = vec![p1_origin];
    full.volkare.as_mut().unwrap().army = Some(standard_four_troop_army());

    apply_propose_volkare_coop(&mut full, 0, &[1], &dist, &mut undo_full).unwrap();
    let e = full.action_epoch;
    apply_legal_action(&mut full, &mut undo_full, 1, &LegalAction::RespondToVolkareCoop { accept: true }, e).unwrap();

    full.players[0].move_points = 5;
    let e = full.action_epoch;
    apply_legal_action(&mut full, &mut undo_full, 0, &LegalAction::Move { target: volkare_coord, cost: 2 }, e).unwrap();
    defeat_all_volkare_troops_in_combat(&mut full);
    finish_combat_leg(&mut full, &mut undo_full, 0);

    full.players[1].move_points = 5;
    let e = full.action_epoch;
    apply_legal_action(&mut full, &mut undo_full, 1, &LegalAction::Move { target: volkare_coord, cost: 2 }, e).unwrap();
    defeat_all_volkare_troops_in_combat(&mut full);
    finish_combat_leg(&mut full, &mut undo_full, 1);

    assert!(full.volkare.as_ref().unwrap().is_defeated);
    assert_eq!(full.volkare.as_ref().unwrap().position, None);
    assert_eq!(full.players[0].position, Some(volkare_coord));
    assert_eq!(full.players[1].position, Some(p1_origin));
    let full_outcome = full.last_volkare_coop_outcome.as_ref().unwrap();
    assert!(full_outcome.all_succeeded);
    assert!(full_outcome.volkare_army_defeated);
    assert_eq!(full_outcome.troops_defeated.len(), 4);
}

#[test]
fn volkare_coop_defense_agreement_subgroup_decline_and_attention_rules() {
    let city_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak, Hero::Arythea], city_coord);
    // Put Volkare on a fortified City with a wall to verify fortifications are FALSE for Defense.
    state.map.hexes.get_mut(&city_coord.key()).unwrap().site = Some(make_site(SiteType::City, true));
    state.volkare.as_mut().unwrap().movement_mode = VolkareMovementMode::Moving;
    state.volkare.as_mut().unwrap().army = Some(standard_four_troop_army());
    state.turn_order = vec![
        mk_types::ids::PlayerId::from(mk_engine::volkare::VOLKARE_ACTOR_ID),
        state.players[0].id.clone(),
        state.players[1].id.clone(),
        state.players[2].id.clone(),
    ];
    state.current_player_index = 0; // Volkare's turn slot
    for p in &mut state.players {
        p.position = Some(city_coord);
    }

    // 1. Coordinator decline reports agreement_reached == false and advances past Volkare.
    let mut declined = state.clone();
    let mut undo_dec = UndoStack::new();
    initiate_volkare_cooperative_defense(
        &mut declined,
        VolkareCoopDefenseOptions {
            defender_player_idxs: vec![0, 1, 2],
            combat_hex_coord: city_coord,
        },
    )
    .unwrap();
    checked(
        &mut declined,
        &mut undo_dec,
        0,
        &LegalAction::DeclineVolkareCoopDefense,
    );
    assert!(declined.pending_volkare_coop.is_none());
    let dec_outcome = declined.last_volkare_coop_outcome.as_ref().unwrap();
    assert_eq!(dec_outcome.mode, VolkareCoopMode::Defense);
    assert!(!dec_outcome.agreement_reached);
    assert_eq!(declined.current_player_index, 1);

    // 2. Invitee decline returns proposal to Proposing for subgroup split (0 for P2).
    initiate_volkare_cooperative_defense(
        &mut state,
        VolkareCoopDefenseOptions {
            defender_player_idxs: vec![0, 1, 2],
            combat_hex_coord: city_coord,
        },
    )
    .unwrap();
    let all_three_dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 1,
            common_count: 0,
        },
        VolkareCoopDistributionEntry {
            player_idx: 2,
            elite_count: 0,
            common_count: 1,
        },
    ];
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ProposeVolkareCoop {
            invited_player_idxs: vec![1, 2],
            distribution: all_three_dist,
        },
    );
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: false },
    );
    assert_eq!(
        state.pending_volkare_coop.as_ref().unwrap().phase,
        VolkareCoopPhase::Proposing
    );

    // Subgroup split: P0 (Full Turn, with stashed ManaSteal!) and P1 (Limited); P2 opts out (0, 0).
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::ManaSteal,
    ));
    state.players[0].used_die_ids.push(SourceDieId::from(DIE_RED_0));
    // P1 holds ONLY Wounds -> FaceVolkareFullTurn MUST be hidden & rejected!
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].used_die_ids.push(SourceDieId::from(DIE_BLUE_1));

    state.scenario_end_triggered = true;
    state.final_turns_remaining = Some(3);

    let subgroup_dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 2,
            elite_count: 0,
            common_count: 0,
        },
    ];
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ProposeVolkareCoop {
            invited_player_idxs: vec![1],
            distribution: subgroup_dist,
        },
    );
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );

    // P0 chooses Full Turn (ManaSteal was stashed, not blocking).
    assert_eq!(
        state.pending_volkare_coop.as_ref().unwrap().phase,
        VolkareCoopPhase::AwaitingAttention
    );
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn,
        },
    );
    assert!(!state.combat.as_ref().unwrap().is_at_fortified_site);
    assert!(!state.combat.as_ref().unwrap().is_wall_fortified);
    finish_combat_leg(&mut state, &mut undo, 0);

    // P1 holds only Wounds -> Full Turn MUST be absent and rejected.
    let p1_legal = enumerate_legal_actions(&state, 1);
    assert!(p1_legal.actions.contains(&LegalAction::ResolveVolkareAttack {
        decision: VolkareAttackDecision::FaceVolkareLimited
    }));
    assert!(!p1_legal.actions.contains(&LegalAction::ResolveVolkareAttack {
        decision: VolkareAttackDecision::FaceVolkareFullTurn
    }));
    let e = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn
        },
        e,
    )
    .is_err());

    // Source dice for BOTH P0 and P1 remain held while P1 decides & fights.
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED_0)]);
    assert_eq!(state.players[1].used_die_ids, vec![SourceDieId::from(DIE_BLUE_1)]);

    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
    );
    assert!(!state.combat.as_ref().unwrap().is_at_fortified_site);
    finish_combat_leg(&mut state, &mut undo, 1);

    // After all legs finish: Limited defender (P1) cleaned up without drawing;
    // Full-Turn defender (P0, len == 1!) is in Step 8 WITHOUT ManaSteal trapping it!
    assert!(state.players[1].used_die_ids.is_empty());
    assert_eq!(state.players[1].deck.len(), 2); // Did not draw cards from deck!
    assert!(state.players[1].hand.iter().all(|c| c.as_str() == CARD_WOUND));
    assert!(state.pending_cooperative_assault_end_turn.is_some());
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED_0)]);

    // P0 completes Step 8 EndTurn -> ManaSteal restored, final_turns_remaining decremented ONCE
    // when P0's skipped regular turn slot is passed (3 -> 2).
    let e = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, e).unwrap();
    assert!(state.players[0].used_die_ids.is_empty());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
    assert_eq!(state.final_turns_remaining, Some(2));
    assert!(state.last_volkare_coop_outcome.is_some());
}

#[test]
fn volkare_coop_high_level_50_distribution_cap_and_custom_split_accepted() {
    let volkare_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) = setup_coop_flat_map(
        &[Hero::Norowas, Hero::Tovak, Hero::Arythea, Hero::Goldyx],
        volkare_coord,
    );
    let neighbors = volkare_coord.neighbors();
    for (idx, p) in state.players.iter_mut().enumerate() {
        p.position = Some(neighbors[idx]);
    }
    let army = create_volkare_army(50, false, &mut state.enemy_tokens, &mut state.rng);
    let (elite, common) = split_volkare_army_by_group(&army.tokens);
    state.volkare.as_mut().unwrap().army = Some(army);

    let bounded = generate_volkare_distributions(&[0, 1, 2, 3], elite.len() as u32, common.len() as u32, false);
    assert!(!bounded.is_empty());
    assert!(bounded.len() <= MAX_ENUMERATED_DISTRIBUTIONS);

    let enumerated = enumerate_legal_actions(&state, 0);
    let mut proposals_by_group: std::collections::BTreeMap<Vec<usize>, usize> =
        std::collections::BTreeMap::new();
    for action in &enumerated.actions {
        if let LegalAction::ProposeVolkareCoop {
            invited_player_idxs,
            ..
        } = action
        {
            *proposals_by_group
                .entry(invited_player_idxs.clone())
                .or_default() += 1;
        }
    }
    assert_eq!(
        proposals_by_group.len(),
        7,
        "4p adjacent to Volkare must enumerate all 7 non-empty invitee subsets"
    );
    for (group, count) in &proposals_by_group {
        assert!(
            *count > 0 && *count <= MAX_ENUMERATED_DISTRIBUTIONS,
            "invitee group {group:?} exceeded per-group cap: {count} > {MAX_ENUMERATED_DISTRIBUTIONS}"
        );
    }

    // Custom valid split accepted directly even when unlikely to be in the capped set.
    let custom = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 2,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 3,
            common_count: 4,
        },
        VolkareCoopDistributionEntry {
            player_idx: 2,
            elite_count: 5,
            common_count: 6,
        },
        VolkareCoopDistributionEntry {
            player_idx: 3,
            elite_count: elite.len() as u32 - 9,
            common_count: common.len() as u32 - 12,
        },
    ];
    apply_propose_volkare_coop(&mut state, 0, &[1, 2, 3], &custom, &mut undo).unwrap();
    assert_eq_dist(&state.pending_volkare_coop.as_ref().unwrap().distribution, &custom);
}

#[test]
fn volkare_coop_undo_checkpoint_and_serde_roundtrip() {
    let volkare_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.volkare.as_mut().unwrap().army = Some(standard_four_troop_army());

    let dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 1,
            common_count: 1,
        },
    ];
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ProposeVolkareCoop {
            invited_player_idxs: vec![1],
            distribution: dist,
        },
    );
    assert!(undo.can_undo());

    // Serde roundtrip preserves pending Volkare coop state.
    let roundtrip: GameState = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert_eq!(
        roundtrip.pending_volkare_coop.as_ref().unwrap().phase,
        VolkareCoopPhase::AwaitingResponses
    );

    // Accepting sets checkpoint (mana die roll + reveal).
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );
    assert!(!undo.can_undo());

    // Entering combat checkpoints; reversible card play inside combat undoes cleanly.
    state.players[0].move_points = 5;
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: volkare_coord,
            cost: 2,
        },
    );
    assert!(!undo.can_undo());

    // Advance to Block phase (no summoners in standard 4-troop army -> reversible);
    // verify sideways Block inside Block phase undoes cleanly.
    checked(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    let first_card = state.players[0].hand[0].clone();
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: first_card,
            sideways_as: mk_types::enums::SidewaysAs::Block,
        },
    );
    assert!(undo.can_undo());
    checked(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(state.players[0].hand.len(), 2);

    // Leg completion checkpoints.
    finish_combat_leg(&mut state, &mut undo, 0);
    assert!(!undo.can_undo());
}

#[test]
fn volkare_coop_assault_blocked_when_scenario_end_triggered_but_defense_allowed() {
    // 1. Assault mode is blocked once scenario_end_triggered is true (even if end_of_round_announced_by is None).
    let volkare_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.volkare.as_mut().unwrap().army = Some(standard_four_troop_army());
    state.end_of_round_announced_by = None;
    state.scenario_end_triggered = true;
    state.final_turns_remaining = Some(2);

    let legal = enumerate_legal_actions(&state, 0);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeVolkareCoop { .. })),
        "Volkare Cooperative Assault must not enumerate when scenario_end_triggered is true"
    );

    let dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 1,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 1,
            common_count: 1,
        },
    ];
    assert!(
        apply_propose_volkare_coop(&mut state, 0, &[1], &dist, &mut undo).is_err(),
        "apply_propose_volkare_coop Assault must fail when scenario_end_triggered is true"
    );

    // 2. Defense mode remains EXEMPT when scenario_end_triggered is true.
    let (mut def_state, mut def_undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    def_state.turn_order = vec![
        mk_types::ids::PlayerId::from(mk_engine::volkare::VOLKARE_ACTOR_ID),
        def_state.players[0].id.clone(),
        def_state.players[1].id.clone(),
    ];
    def_state.current_player_index = 0;
    def_state.players[0].position = Some(volkare_coord);
    def_state.players[1].position = Some(volkare_coord);
    def_state.volkare.as_mut().unwrap().army = Some(standard_four_troop_army());
    def_state.end_of_round_announced_by = None;
    def_state.scenario_end_triggered = true;
    def_state.final_turns_remaining = Some(2);

    initiate_volkare_cooperative_defense(
        &mut def_state,
        VolkareCoopDefenseOptions {
            defender_player_idxs: vec![0, 1],
            combat_hex_coord: volkare_coord,
        },
    )
    .expect("Volkare Cooperative Defense initiation must still succeed");
    assert_eq!(def_state.pending_volkare_coop.as_ref().unwrap().proposer_idx, 0);

    let def_legal = enumerate_legal_actions(&def_state, 0);
    assert!(
        def_legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeVolkareCoop { .. })),
        "Volkare Cooperative Defense proposals must remain enumerated when scenario_end_triggered is true"
    );
    apply_propose_volkare_coop(&mut def_state, 0, &[1], &dist, &mut def_undo)
        .expect("Volkare Cooperative Defense proposal must succeed when scenario_end_triggered is true");
}

#[test]
fn volkare_coop_assault_enumerates_non_empty_invitee_subsets() {
    let volkare_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) = setup_coop_flat_map(
        &[Hero::Norowas, Hero::Tovak, Hero::Goldyx],
        volkare_coord,
    );
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.players[2].position = Some(HexCoord::new(1, 1));

    // Case A: 2-troop army (1 Elite, 1 Common) with 3 adjacent heroes -> full group [1, 2]
    // cannot give >=1 troop per player, so subsets [1] and [2] must be enumerated.
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 2,
        tokens: vec![
            hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::Red, false),
            hex_enemy(ENEMY_ORC_TRACKER, 1, EnemyColor::Green, false),
        ],
    });

    let legal_2 = enumerate_legal_actions(&state, 0);
    let mut subsets_2 = Vec::new();
    for action in &legal_2.actions {
        if let LegalAction::ProposeVolkareCoop {
            invited_player_idxs,
            ..
        } = action
        {
            if !subsets_2.contains(invited_player_idxs) {
                subsets_2.push(invited_player_idxs.clone());
            }
        }
    }
    assert_eq!(
        subsets_2,
        vec![vec![1], vec![2]],
        "3p around 2-troop Volkare must enumerate valid 2-player subsets [1] and [2]"
    );

    let first_action = legal_2
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::ProposeVolkareCoop { .. }))
        .cloned()
        .expect("subset proposal must be present");
    apply_checked_action(&mut state, &mut undo, 0, &first_action, legal_2.epoch)
        .expect("applying enumerated Volkare subset proposal must succeed");

    // Case B: 3-troop army (2 Elite, 1 Common) -> all non-empty subsets [1], [2], [1, 2].
    let (mut state_3, _undo_3) = setup_coop_flat_map(
        &[Hero::Norowas, Hero::Tovak, Hero::Goldyx],
        volkare_coord,
    );
    state_3.players[0].position = Some(HexCoord::new(0, 0));
    state_3.players[1].position = Some(HexCoord::new(2, 0));
    state_3.players[2].position = Some(HexCoord::new(1, 1));
    state_3.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 3,
        tokens: vec![
            hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::Red, false),
            hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false),
            hex_enemy(ENEMY_ORC_TRACKER, 1, EnemyColor::Green, false),
        ],
    });

    let legal_3 = enumerate_legal_actions(&state_3, 0);
    let mut subsets_3 = Vec::new();
    for action in &legal_3.actions {
        if let LegalAction::ProposeVolkareCoop {
            invited_player_idxs,
            ..
        } = action
        {
            if !subsets_3.contains(invited_player_idxs) {
                subsets_3.push(invited_player_idxs.clone());
            }
        }
    }
    assert_eq!(
        subsets_3,
        vec![vec![1], vec![2], vec![1, 2]],
        "3p around 3-troop Volkare must enumerate all non-empty invitee subsets in deterministic order"
    );
}

#[test]
fn volkare_coop_assault_pre_move_allows_move_cards_for_both_initiatives() {
    let volkare_coord = HexCoord::new(1, 0);
    for (proposer, invitee) in [(0usize, 1usize), (1usize, 0usize)] {
        let (mut state, mut undo) =
            setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
        state.current_player_index = proposer as u32;
        state.players[0].position = Some(HexCoord::new(0, 0));
        state.players[1].position = Some(HexCoord::new(2, 0));
        state.source.dice.clear();
        state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
            level: 2,
            tokens: vec![
                hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::Red, false),
                hex_enemy(ENEMY_ORC_TRACKER, 1, EnemyColor::Green, false),
            ],
        });
        for idx in [proposer, invitee] {
            state.players[idx].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
            state.players[idx].flags.insert(PlayerFlags::TACTIC_FLIPPED);
            state.players[idx].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
            state.players[idx].crystals.green = 1;
            state.players[idx].crystals.blue = 1;
            state.players[idx].skills = vec![SkillId::from(SKILL_GOLDYX_FLIGHT)];
        }

        // Confirm Flight is legal before proposing so the Pre-Move block is not masked.
        let before_legal = enumerate_legal_actions(&state, proposer);
        assert!(
            before_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_FLIGHT
            )),
            "Flight must be offered before proposing Volkare assault (initiative {proposer})"
        );

        let distribution = vec![
            VolkareCoopDistributionEntry {
                player_idx: proposer,
                elite_count: 1,
                common_count: 0,
            },
            VolkareCoopDistributionEntry {
                player_idx: invitee,
                elite_count: 0,
                common_count: 1,
            },
        ];
        apply_propose_volkare_coop(&mut state, proposer, &[invitee], &distribution, &mut undo)
            .unwrap();
        let respond = LegalAction::RespondToVolkareCoop { accept: true };
        checked(&mut state, &mut undo, invitee, &respond);
        assert_eq!(
            state.pending_volkare_coop.as_ref().unwrap().phase,
            VolkareCoopPhase::PreMove
        );
        assert!(state.players[proposer]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));

        // Proposer: Basic & Powered March/Stamina offered, Flight blocked.
        let p_legal = enumerate_legal_actions_with_undo(&state, proposer, &undo);
        assert!(
            !p_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_FLIGHT
            )),
            "Flight must stay blocked in Volkare Pre-Move (initiative {proposer})"
        );
        let march_basic = p_legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
            ))
            .cloned()
            .expect("Proposer must be offered Basic March in Volkare Pre-Move");
        let march_powered = p_legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::PlayCardPowered { hand_index: 0, card_id, .. } if card_id.as_str() == CARD_MARCH
            ))
            .cloned()
            .expect("Proposer must be offered Powered March in Volkare Pre-Move");
        assert!(p_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { hand_index: 1, card_id } if card_id.as_str() == CARD_STAMINA
        )));
        assert!(p_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { hand_index: 1, card_id, .. } if card_id.as_str() == CARD_STAMINA
        )));

        let (chosen, expected_move) = if proposer == 0 {
            (march_basic, 2)
        } else {
            (march_powered, 4)
        };
        checked(&mut state, &mut undo, proposer, &chosen);
        assert_eq!(state.players[proposer].move_points, expected_move);

        let p_after = enumerate_legal_actions_with_undo(&state, proposer, &undo);
        let move_in = p_after
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::Move { target, cost } if *target == volkare_coord && *cost == 2))
            .cloned()
            .expect("Proposer must be able to enter Volkare's hex after playing March");
        checked(&mut state, &mut undo, proposer, &move_in);
        finish_combat_leg(&mut state, &mut undo, proposer);
        assert_eq!(
            state.pending_volkare_coop.as_ref().unwrap().phase,
            VolkareCoopPhase::PreMove
        );

        // Invitee: Basic & Powered March/Stamina offered and executable.
        let i_legal = enumerate_legal_actions_with_undo(&state, invitee, &undo);
        let i_march_basic = i_legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
            ))
            .cloned()
            .expect("Invitee must be offered Basic March in Volkare Pre-Move");
        assert!(i_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, .. } if card_id.as_str() == CARD_MARCH
        )));
        assert!(i_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { hand_index: 1, card_id } if card_id.as_str() == CARD_STAMINA
        )));
        assert!(i_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { hand_index: 1, card_id, .. } if card_id.as_str() == CARD_STAMINA
        )));
        checked(&mut state, &mut undo, invitee, &i_march_basic);
        assert_eq!(state.players[invitee].move_points, 2);
        let i_after = enumerate_legal_actions_with_undo(&state, invitee, &undo);
        assert!(i_after.actions.iter().any(|a| matches!(
            a,
            LegalAction::Move { target, cost } if *target == volkare_coord && *cost == 2
        )));
    }
}

#[test]
fn volkare_coop_pre_move_keeps_move_and_sideways_after_pursuit() {
    let volkare_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) = setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.source.dice.clear();
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 2,
        tokens: vec![
            hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::Red, false),
            hex_enemy(ENEMY_ORC_TRACKER, 1, EnemyColor::Green, false),
        ],
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    state.players[0].crystals.green = 1;
    state.players[0]
        .flags
        .insert(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);

    let distribution = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 0,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 0,
            common_count: 1,
        },
    ];
    apply_propose_volkare_coop(&mut state, 0, &[1], &distribution, &mut undo).unwrap();
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );
    assert_eq!(
        state.pending_volkare_coop.as_ref().unwrap().phase,
        VolkareCoopPhase::PreMove
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
    )));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { hand_index: 0, card_id, .. } if card_id.as_str() == CARD_MARCH
    )));
    let sideways_move = legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::PlayCardSideways {
                hand_index: 1,
                card_id,
                sideways_as: SidewaysAs::Move,
            } if card_id.as_str() == CARD_SWIFTNESS
        ))
        .cloned()
        .expect("Sideways Move must stay legal in Volkare Pre-Move after Pursuit resolved");
    checked(&mut state, &mut undo, 0, &sideways_move);
    assert_eq!(state.players[0].move_points, 1);
}

fn configure_volkare_turn_start_fixtures(state: &mut GameState, invitee_idx: usize) {
    use mk_data::cards::CARD_MANA_CLAIM;
    use mk_data::tactics::TACTIC_SPARING_POWER;
    use mk_types::ids::ModifierId;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    let invitee_pos = state.players[invitee_idx].position.unwrap();
    state.map.hexes.insert(
        invitee_pos.key(),
        make_hex(invitee_pos, Terrain::Plains, Some(make_site(SiteType::MagicalGlade, false))),
    );
    let invitee_id = state.players[invitee_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("vk_test_mana_claim"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_CLAIM),
            player_id: invitee_id.clone(),
        },
        duration: ModifierDuration::Round,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ManaClaimSustained {
            color: BasicManaColor::Blue,
            claimed_die_id: SourceDieId::from("vk_test_claimed_die"),
        },
        created_at_round: 1,
        created_by_player_id: invitee_id,
    });
    let invitee = &mut state.players[invitee_idx];
    invitee.pure_mana.clear();
    invitee.selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    invitee
        .flags
        .remove(PlayerFlags::TACTIC_FLIPPED | PlayerFlags::SPARING_POWER_USED_THIS_TURN);
    invitee.deck = vec![CardId::from(CARD_MARCH)];
    invitee.pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::ManaSteal,
    ));
    invitee.pending.stashed_turn_start_pending = None;
}

fn setup_volkare_assault_two_player() -> (GameState, UndoStack, HexCoord) {
    let volkare_coord = HexCoord::new(1, 0);
    let p0_origin = HexCoord::new(0, 0);
    let p1_origin = HexCoord::new(2, 0);
    let (mut state, mut undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;
    state.players[0].position = Some(p0_origin);
    state.players[1].position = Some(p1_origin);
    state.map.hexes.insert(
        p0_origin.key(),
        make_hex(p0_origin, Terrain::Plains, Some(make_site(SiteType::MagicalGlade, false))),
    );
    state.players[0].pure_mana.clear();
    configure_volkare_turn_start_fixtures(&mut state, 1);
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 2,
        tokens: vec![
            hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::Red, false),
            hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false),
        ],
    });
    let dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 0,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 0,
            common_count: 1,
        },
    ];
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ProposeVolkareCoop {
            invited_player_idxs: vec![1],
            distribution: dist,
        },
    );
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );
    (state, undo, volkare_coord)
}

fn assert_volkare_invitee_turn_start_effects(state: &GameState, initial_turn: u32) {
    use mk_types::state::ManaTokenSource;

    assert_eq!(state.turn_number, initial_turn + 1);
    assert!(state.players[0].pure_mana.is_empty());
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::TOOK_TURN_IN_ADVANCE)
    );
    let invitee = &state.players[1];
    assert_eq!(
        invitee
            .pure_mana
            .iter()
            .map(|t| (t.color, t.source))
            .collect::<Vec<_>>(),
        vec![
            (ManaColor::Blue, ManaTokenSource::Die),
            (ManaColor::Gold, ManaTokenSource::Effect),
        ]
    );
    assert!(matches!(
        invitee.pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
    ));
    assert!(invitee
        .flags
        .contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));
    assert!(matches!(
        invitee.pending.stashed_turn_start_pending.as_deref(),
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
}

#[test]
fn volkare_coop_assault_invitee_receives_turn_start_effects_after_combat() {
    let (mut state, mut undo, volkare_coord) = setup_volkare_assault_two_player();
    let initial_turn = state.turn_number;
    assert!(state.players[0].pure_mana.is_empty());

    state.players[0].move_points = 2;
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: volkare_coord,
            cost: 2,
        },
    );
    finish_combat_leg(&mut state, &mut undo, 0);

    assert_volkare_invitee_turn_start_effects(&state, initial_turn);

    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveTacticDecision {
            data: mk_types::legal_action::TacticDecisionData::SparingPowerStash,
        },
    );
    state.players[1].move_points = 2;
    let invitee_legal = enumerate_legal_actions(&state, 1);
    assert!(invitee_legal.actions.contains(&LegalAction::Move {
        target: volkare_coord,
        cost: 2,
    }));
}

#[test]
fn volkare_coop_assault_invitee_receives_turn_start_effects_after_skip_unaffordable_entry() {
    let (mut state, mut undo, _volkare_coord) = setup_volkare_assault_two_player();
    let initial_turn = state.turn_number;

    state.players[0].hand.clear();
    state.players[0].move_points = 0;
    state.players[0].units.clear();
    state.players[0].skills.clear();

    checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);

    assert_volkare_invitee_turn_start_effects(&state, initial_turn);
}

#[test]
fn volkare_coop_defense_limited_combat_does_not_run_turn_start_effects() {
    let volkare_coord = HexCoord::new(1, 0);
    let (mut state, mut undo) =
        setup_coop_flat_map(&[Hero::Norowas, Hero::Tovak], volkare_coord);
    state.time_of_day = mk_types::enums::TimeOfDay::Day;
    state.turn_order = vec![
        mk_types::ids::PlayerId::from(mk_engine::volkare::VOLKARE_ACTOR_ID),
        state.players[0].id.clone(),
        state.players[1].id.clone(),
    ];
    state.current_player_index = 0;
    state.players[0].position = Some(volkare_coord);
    state.players[1].position = Some(volkare_coord);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    configure_volkare_turn_start_fixtures(&mut state, 1);
    state.players[1].pending.active = None;
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 2,
        tokens: vec![
            hex_enemy(ENEMY_FIRE_DRAGON, 1, EnemyColor::Red, false),
            hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false),
        ],
    });

    initiate_volkare_cooperative_defense(
        &mut state,
        VolkareCoopDefenseOptions {
            defender_player_idxs: vec![0, 1],
            combat_hex_coord: volkare_coord,
        },
    )
    .unwrap();
    let dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 0,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 0,
            common_count: 1,
        },
    ];
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ProposeVolkareCoop {
            invited_player_idxs: vec![1],
            distribution: dist,
        },
    );
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );

    let initial_turn = state.turn_number;
    // Defense ordering starts after Volkare's slot (index 0), so P0 goes first and hands off
    // to P1 (configured with Glade/ManaClaimSustained/SparingPower) via on_leg_combat_ended.
    let first_idx = state
        .pending_volkare_coop
        .as_ref()
        .unwrap()
        .participants[0]
        .player_idx;
    let second_idx = state
        .pending_volkare_coop
        .as_ref()
        .unwrap()
        .participants[1]
        .player_idx;
    assert_eq!((first_idx, second_idx), (0, 1));
    checked(
        &mut state,
        &mut undo,
        first_idx,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
    );
    finish_combat_leg(&mut state, &mut undo, first_idx);

    assert_eq!(state.turn_number, initial_turn);
    assert!(state.players[1].pure_mana.is_empty());
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::VolkareAttack(_))
    ));
    checked(
        &mut state,
        &mut undo,
        second_idx,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
    );
    assert_eq!(state.turn_number, initial_turn);
    assert!(state.players[1].pure_mana.is_empty());
    assert!(state.players[1].pending.active.is_none());
}
