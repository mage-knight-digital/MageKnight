//! Cooperative Faction Leader assault (#531): leader spaces as cooperative targets,
//! deferred level-marker settlement, per-participant summons, and defeat repositioning.

use super::*;
use crate::combat_resolution::player_faces_enemy;
use crate::legal_actions::combat::eligible_attack_targets;
use crate::liberation::{
    is_location_liberated, mark_location_for_liberation, LiberationConfig,
};
use crate::setup::create_multiplayer_game;
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{first_reconnaissance_2p, SCENARIO_FIRST_RECONNAISSANCE_2P};
use mk_types::enums::Faction::DarkCrusaders;
use mk_types::hex::{HexCoord, HexEdge};
use mk_types::state::{HexEnemy, HexState, Site};

const POS: HexCoord = HexCoord { q: 2, r: 0 };

struct Game {
    state: GameState,
    undo: UndoStack,
    origins: [HexCoord; 2],
}

/// Two players adjacent to `POS`, a Dark Crusader leader at `level` standing there with
/// `tokens` accompanying enemies on a plain hex (`site` optional).
fn game(level: u8, tokens: usize, site: Option<SiteType>) -> Game {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    for player in &mut state.players {
        player.selected_tactic = Some(TacticId::from(mk_data::tactics::TACTIC_PLANNING));
        player.flags.insert(PlayerFlags::TACTIC_FLIPPED);
    }
    let mut hex = HexState {
        coord: POS,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: site.map(|site_type| Site {
            site_type,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: arrayvec::ArrayVec::new(),
        enemies: arrayvec::ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    for copy in 1..=tokens as u32 {
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, copy)),
            color: EnemyColor::Gray,
            is_revealed: true,
        });
    }
    state.map.hexes.insert(POS.key(), hex);
    state.faction_leaders.insert(
        DarkCrusaders,
        FactionLeaderState {
            faction: DarkCrusaders,
            initial_level: level,
            current_level: level,
            marked_levels: Default::default(),
            position: Some(POS),
            defeated: false,
        },
    );
    let neighbors = POS.neighbors();
    let origins = [neighbors[0], neighbors[1]];
    state.players[0].position = Some(origins[0]);
    state.players[1].position = Some(origins[1]);
    Game {
        state,
        undo: UndoStack::new(),
        origins,
    }
}

fn proposals(state: &GameState) -> Vec<LegalAction> {
    crate::legal_actions::enumerate_legal_actions(state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::ProposeCooperativeAssault { hex_coord, .. } if *hex_coord == POS))
        .collect()
}

/// Propose with the first legal split and have player 1 accept: player 0 is now in Pre-Move.
fn agree(game: &mut Game) {
    apply_enumerated_for(&mut game.state, &mut game.undo, 0, |a| {
        matches!(a, LegalAction::ProposeCooperativeAssault { hex_coord, .. } if *hex_coord == POS)
    });
    apply_enumerated_for(&mut game.state, &mut game.undo, 1, |a| {
        matches!(a, LegalAction::RespondToCooperativeProposal { accept: true })
    });
}

fn enter(game: &mut Game, idx: usize) {
    game.state.players[idx].move_points = 10;
    apply_enumerated_for(&mut game.state, &mut game.undo, idx, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == POS)
    });
    assert!(game.state.combat.is_some(), "player {idx} must be in combat");
}

fn end_phase(game: &mut Game, idx: usize) {
    apply_enumerated_for(&mut game.state, &mut game.undo, idx, |a| {
        matches!(a, LegalAction::EndCombatPhase)
    });
}

fn finish_combat(game: &mut Game, idx: usize) {
    for _ in 0..8 {
        if game.state.combat.is_none() {
            return;
        }
        end_phase(game, idx);
    }
    assert!(game.state.combat.is_none(), "combat must end");
}

fn leader_instance(state: &GameState) -> CombatInstanceId {
    state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.is_faction_leader())
        .unwrap()
        .instance_id
        .clone()
}

/// Select `target` and resolve a ranged Fire attack of `amount` as player `idx`.
fn ranged_fire_at_target(game: &mut Game, idx: usize, target: CombatInstanceId, amount: u32) {
    {
        let attack = &mut game.state.players[idx].combat_accumulator.attack;
        attack.ranged = amount;
        attack.ranged_elements.fire = amount;
    }
    let pid = game.state.players[idx].id.clone();
    let eligible = eligible_attack_targets(
        game.state.combat.as_ref().unwrap(),
        CombatType::Ranged,
        &[],
        Some(pid.as_str()),
    );
    let index = eligible.iter().position(|id| *id == target).expect("target must be eligible");
    let epoch = game.state.action_epoch;
    apply_legal_action(
        &mut game.state,
        &mut game.undo,
        idx,
        &LegalAction::SubsetSelect { index },
        epoch,
    )
    .unwrap();
    if game.state.players[idx].pending.has_active() {
        let epoch = game.state.action_epoch;
        apply_legal_action(
            &mut game.state,
            &mut game.undo,
            idx,
            &LegalAction::SubsetConfirm,
            epoch,
        )
        .unwrap();
    }
    let epoch = game.state.action_epoch;
    apply_legal_action(
        &mut game.state,
        &mut game.undo,
        idx,
        &LegalAction::ResolveAttack,
        epoch,
    )
    .unwrap();
}

/// Select the leader and resolve a ranged Fire attack of `amount` as player `idx`.
fn ranged_fire_at_leader(game: &mut Game, idx: usize, amount: u32) {
    let leader = leader_instance(&game.state);
    ranged_fire_at_target(game, idx, leader, amount);
}

fn marked(state: &GameState) -> Vec<u8> {
    state.faction_leaders[&DarkCrusaders]
        .marked_levels
        .keys()
        .copied()
        .collect()
}

#[test]
fn leader_space_is_offered_but_a_graveyard_or_bare_hex_is_not() {
    let game_with_leader = game(4, 2, None);
    assert!(!proposals(&game_with_leader.state).is_empty());

    // Graveyard guarded only by regular enemies: an adventure site, never a target.
    let mut graveyard = game(4, 2, Some(SiteType::Graveyard));
    graveyard.state.faction_leaders.clear();
    assert!(proposals(&graveyard.state).is_empty());
    // Even a leader standing on a Graveyard or Dungeon cannot be assaulted cooperatively.
    assert!(proposals(&game(4, 2, Some(SiteType::Graveyard)).state).is_empty());
    assert!(proposals(&game(4, 2, Some(SiteType::Dungeon)).state).is_empty());
    // A Necropolis (city-equivalent) can.
    assert!(!proposals(&game(4, 2, Some(SiteType::Necropolis)).state).is_empty());

    // A city the scenario has closed cannot be assaulted by way of a leader standing on it.
    let mut closed = game(4, 2, Some(SiteType::City));
    closed.state.scenario_config.cities_can_be_entered = false;
    assert!(proposals(&closed.state).is_empty());

    // A defeated leader is not a target either.
    let mut defeated = game(4, 2, None);
    defeated.state.faction_leaders.get_mut(&DarkCrusaders).unwrap().defeated = true;
    assert!(proposals(&defeated.state).is_empty());

    // A bare hex (no site, no leader) is never a target.
    let mut bare = game(4, 0, None);
    bare.state.faction_leaders.clear();
    assert!(proposals(&bare.state).is_empty());
}

#[test]
fn leader_with_fewer_tokens_than_players_may_give_empty_shares() {
    let g = game(4, 0, None);
    let found = proposals(&g.state);
    assert_eq!(found.len(), 1);
    assert!(matches!(
        &found[0],
        LegalAction::ProposeCooperativeAssault { distribution, .. } if distribution == &[(0, 0), (1, 0)]
    ));
    // A city keeps its at-least-one-each rule.
    assert!(crate::cooperative_assault::generate_distributions(
        CooperativeAssaultTarget::City,
        0,
        &[1],
        1,
    )
    .is_empty());
}

#[test]
fn level_marker_waits_for_the_last_participant_and_the_initiator_stays_on_defeat() {
    let mut g = game(2, 2, None);
    agree(&mut g);
    // Level-2 leader is Physical resistant; Fire 8 marks levels 2 and 1.
    enter(&mut g, 0);
    assert_eq!(g.state.players[0].reputation, 0, "unfortified entry costs no Reputation");
    ranged_fire_at_leader(&mut g, 0, 8);
    assert_eq!(marked(&g.state), vec![1, 2]);
    finish_combat(&mut g, 0);

    // The first participant is done, but the marker has not moved.
    let leader = &g.state.faction_leaders[&DarkCrusaders];
    assert!(!leader.defeated && leader.current_level == 2 && leader.position == Some(POS));

    // The second participant still faces the leader, cannot attack it, and still takes its damage.
    enter(&mut g, 1);
    let (leader_idx, leader_id, p1_token_id) = {
        let combat = g.state.combat.as_ref().unwrap();
        let (idx, leader_enemy) = combat
            .enemies
            .iter()
            .enumerate()
            .find(|(_, e)| e.is_faction_leader())
            .unwrap();
        assert!(!leader_enemy.is_defeated);
        assert!(player_faces_enemy(combat, g.state.players[1].id.as_str(), leader_enemy));
        assert!(combat.exhausted_leader_ids.contains(&leader_enemy.instance_id));
        let pid = g.state.players[1].id.clone();
        assert!(!eligible_attack_targets(combat, CombatType::Ranged, &[], Some(pid.as_str()))
            .contains(&leader_enemy.instance_id));
        let token_id = combat
            .enemies
            .iter()
            .find(|e| !e.is_faction_leader())
            .unwrap()
            .instance_id
            .clone();
        (idx, leader_enemy.instance_id.clone(), token_id)
    };
    // Defeat P1's accompanying token first so ONLY the exhausted leader remains to deal damage.
    ranged_fire_at_target(&mut g, 1, p1_token_id, 10);
    let wounds_before = g.state.players[1]
        .hand
        .iter()
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    // Advance RangedSiege -> Block -> AssignDamage without blocking; with no units, ending Block
    // auto-assigns the exhausted leader's attack damage directly to P1.
    end_phase(&mut g, 1);
    assert_eq!(g.state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    end_phase(&mut g, 1);
    assert_eq!(g.state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert!(g.state.combat.as_ref().unwrap().enemies[leader_idx].damage_assigned);
    let wounds_after = g.state.players[1]
        .hand
        .iter()
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    assert!(
        wounds_after > wounds_before,
        "exhausted leader {leader_id} must still wound the later participant"
    );
    finish_combat(&mut g, 1);

    let leader = &g.state.faction_leaders[&DarkCrusaders];
    assert!(leader.defeated && leader.current_level == 0 && leader.position.is_none());
    assert_eq!(g.state.players[0].position, Some(POS), "initiator stays");
    assert_eq!(g.state.players[1].position, Some(g.origins[1]), "invitee withdraws");
}

#[test]
fn surviving_leader_sends_every_participant_home() {
    let mut g = game(2, 2, None);
    agree(&mut g);
    enter(&mut g, 0);
    ranged_fire_at_leader(&mut g, 0, 4); // marks level 2 only
    assert_eq!(marked(&g.state), vec![2]);
    finish_combat(&mut g, 0);
    assert_eq!(g.state.faction_leaders[&DarkCrusaders].current_level, 2);
    enter(&mut g, 1);
    finish_combat(&mut g, 1);

    let leader = &g.state.faction_leaders[&DarkCrusaders];
    assert!(!leader.defeated && leader.current_level == 1);
    assert_eq!(g.state.players[0].position, Some(g.origins[0]));
    assert_eq!(g.state.players[1].position, Some(g.origins[1]));
}

#[test]
fn a_last_participant_who_cannot_pay_still_settles_the_leader() {
    let mut g = game(1, 0, None);
    agree(&mut g);
    enter(&mut g, 0);
    ranged_fire_at_leader(&mut g, 0, 40);
    finish_combat(&mut g, 0);
    assert!(!g.state.faction_leaders[&DarkCrusaders].defeated);

    // Player 1 has nothing playable and no Move: the exhaustion safeguard ends their entry.
    g.state.players[1].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)].into();
    g.state.players[1].move_points = 0;
    apply_enumerated_for(&mut g.state, &mut g.undo, 1, |a| matches!(a, LegalAction::EndTurn));

    let leader = &g.state.faction_leaders[&DarkCrusaders];
    assert!(leader.defeated);
    assert_eq!(g.state.players[0].position, Some(POS));
    assert_eq!(g.state.players[1].position, Some(g.origins[1]));
}

#[test]
fn each_participant_draws_their_own_summons_at_a_summon_only_level() {
    let mut g = game(4, 0, None);
    agree(&mut g);
    for idx in 0..2 {
        enter(&mut g, idx);
        end_phase(&mut g, idx);
        let combat = g.state.combat.as_ref().unwrap();
        assert_eq!(combat.phase, CombatPhase::Block);
        let summoned: Vec<_> = combat.enemies.iter().filter(|e| e.is_summoned()).collect();
        assert_eq!(summoned.len(), 2, "player {idx} draws a fresh pair");
        finish_combat(&mut g, idx);
        assert!(g.state.combat.is_none());
    }
}

fn liberation_game(tokens: usize) -> Game {
    let mut g = game(1, tokens, Some(SiteType::Necropolis));
    let mut config = LiberationConfig::for_site(SiteType::Necropolis, Vec::new());
    config.spawn_immediately = false;
    mark_location_for_liberation(&mut g.state, POS, config).unwrap();
    g
}

#[test]
fn defeating_the_leader_and_every_token_liberates_a_necropolis_for_the_initiator() {
    let mut g = liberation_game(2);
    let p0_id = g.state.players[0].id.clone();
    agree(&mut g);
    enter(&mut g, 0);
    assert!(g.state.combat.as_ref().unwrap().night_mana_rules);
    let rep = g.state.players[0].reputation;
    let p0_token = g
        .state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| !e.is_faction_leader())
        .unwrap()
        .instance_id
        .clone();
    ranged_fire_at_target(&mut g, 0, p0_token, 10);
    ranged_fire_at_leader(&mut g, 0, 40);
    finish_combat(&mut g, 0);

    // After P0 finishes, P0's token is gone, one token remains, and the Necropolis is NOT
    // prematurely conquered or shielded during intermediate cooperative combat_end.
    assert!(!is_location_liberated(&g.state, POS));
    let hex_mid = &g.state.map.hexes[&POS.key()];
    assert_eq!(hex_mid.enemies.len(), 1);
    assert!(hex_mid.shield_tokens.is_empty());
    assert!(!hex_mid.site.as_ref().unwrap().is_conquered);

    // P1 defeats the last accompanying token; finalization liberates for the initiator and
    // emits ReputationChanged for the initiator on P1's final action.
    enter(&mut g, 1);
    let p1_token = g
        .state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| !e.is_faction_leader())
        .unwrap()
        .instance_id
        .clone();
    ranged_fire_at_target(&mut g, 1, p1_token, 10);
    let mut final_events = Vec::new();
    for _ in 0..8 {
        if g.state.combat.is_none() {
            break;
        }
        let res = apply_enumerated_for(&mut g.state, &mut g.undo, 1, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
        final_events.extend(res.events);
    }
    assert!(g.state.combat.is_none());

    assert!(is_location_liberated(&g.state, POS));
    let hex_after = &g.state.map.hexes[&POS.key()];
    assert!(hex_after.enemies.is_empty(), "all accompanying tokens must be reconciled");
    assert_eq!(
        hex_after.shield_tokens,
        vec![p0_id.clone()],
        "must place exactly one liberation shield (no duplicate from combat_end)"
    );
    let site = &g.state.map.liberation_sites[&POS.key()];
    assert_eq!(site.liberated_by.as_ref(), Some(&p0_id));
    assert_eq!(g.state.players[0].reputation, rep + 1);
    assert_eq!(g.state.players[0].position, Some(POS));
    assert!(
        final_events.iter().any(|e| matches!(
            e,
            mk_types::events::GameEvent::ReputationChanged {
                player_id,
                old_value,
                new_value,
            } if *player_id == p0_id && *old_value == rep && *new_value == rep + 1
        )),
        "final invitee action must emit initiator's ReputationChanged event: {final_events:?}"
    );
}

#[test]
fn surviving_tokens_keep_the_necropolis_locked_even_after_the_leader_falls() {
    let mut g = liberation_game(1);
    agree(&mut g);
    enter(&mut g, 0);
    ranged_fire_at_leader(&mut g, 0, 40);
    finish_combat(&mut g, 0);
    g.state.players[1].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)].into();
    g.state.players[1].move_points = 0;
    apply_enumerated_for(&mut g.state, &mut g.undo, 1, |a| matches!(a, LegalAction::EndTurn));

    assert!(g.state.faction_leaders[&DarkCrusaders].defeated);
    assert!(!is_location_liberated(&g.state, POS));
}

#[test]
fn proposals_and_state_without_a_target_load_as_city() {
    let json = r#"{"proposer_idx":0,"hex_coord":{"q":0,"r":0},"invited_player_idxs":[1],"distribution":[[0,1],[1,1]],"accepted_player_idxs":[]}"#;
    let proposal: CooperativeAssaultProposal = serde_json::from_str(json).unwrap();
    assert_eq!(proposal.target, CooperativeAssaultTarget::City);
    let leader = CooperativeAssaultTarget::FactionLeader { faction: DarkCrusaders };
    let round_trip: CooperativeAssaultTarget =
        serde_json::from_str(&serde_json::to_string(&leader).unwrap()).unwrap();
    assert_eq!(round_trip, leader);
}

#[test]
fn a_proposer_who_skips_entry_does_not_take_the_space_when_the_invitee_wins() {
    let mut g = game(1, 0, None);
    agree(&mut g);
    // The initiator cannot pay and skips; only entered participants ever move.
    g.state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)].into();
    g.state.players[0].move_points = 0;
    apply_enumerated_for(&mut g.state, &mut g.undo, 0, |a| matches!(a, LegalAction::EndTurn));
    enter(&mut g, 1);
    ranged_fire_at_leader(&mut g, 1, 40);
    finish_combat(&mut g, 1);

    assert!(g.state.faction_leaders[&DarkCrusaders].defeated);
    assert_eq!(g.state.players[0].position, Some(g.origins[0]));
    assert_eq!(g.state.players[1].position, Some(g.origins[1]));
}

#[test]
fn a_pending_guard_batch_keeps_the_necropolis_locked_and_is_preserved() {
    let mut g = game(1, 0, Some(SiteType::Necropolis));
    let mut config = LiberationConfig::for_site(
        SiteType::Necropolis,
        vec![mk_types::state::LiberationEnemySpawn {
            color: EnemyColor::Green,
            faction: None,
            count: 1,
            is_revealed: false,
        }],
    );
    config.spawn_immediately = false;
    mark_location_for_liberation(&mut g.state, POS, config).unwrap();
    agree(&mut g);
    enter(&mut g, 0);
    ranged_fire_at_leader(&mut g, 0, 40);
    finish_combat(&mut g, 0);
    g.state.players[1].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)].into();
    g.state.players[1].move_points = 0;
    apply_enumerated_for(&mut g.state, &mut g.undo, 1, |a| matches!(a, LegalAction::EndTurn));

    assert!(g.state.faction_leaders[&DarkCrusaders].defeated);
    assert!(!is_location_liberated(&g.state, POS));
    assert_eq!(g.state.map.liberation_sites[&POS.key()].pending_spawns.len(), 1);
}

#[test]
fn leader_entry_pays_the_wall_surcharge_like_ordinary_movement() {
    let mut g = game(1, 0, None);
    g.state.map.walls.insert(HexEdge::new(g.origins[0], POS));
    agree(&mut g);
    // Plains cost 2 plus 1 for the wall.
    g.state.players[0].move_points = 10;
    let legal = crate::legal_actions::enumerate_legal_actions(&g.state, 0);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, cost: 3 } if *target == POS)));
}

#[test]
fn leader_entry_across_wall_fortifies_leader_in_combat() {
    let mut g = game(1, 0, None);
    g.state.map.walls.insert(HexEdge::new(g.origins[0], POS));
    agree(&mut g);
    enter(&mut g, 0);
    let combat = g.state.combat.as_ref().expect("in combat after leader entry");
    assert!(combat.is_wall_fortified);
    let ranged = crate::legal_actions::combat::eligible_attack_targets(
        combat,
        CombatType::Ranged,
        &g.state.active_modifiers,
        Some(g.state.players[0].id.as_str()),
    );
    assert!(
        ranged.is_empty(),
        "Assaulting a Faction Leader across a wall must fortify it against Ranged attacks"
    );
}

#[test]
fn a_second_leader_on_the_location_keeps_it_locked() {
    let mut g = liberation_game(0);
    g.state.faction_leaders.insert(
        Faction::Elementalist,
        FactionLeaderState {
            faction: Faction::Elementalist,
            initial_level: 1,
            current_level: 1,
            marked_levels: Default::default(),
            position: Some(POS),
            defeated: false,
        },
    );
    agree(&mut g);
    enter(&mut g, 0);
    ranged_fire_at_leader(&mut g, 0, 40);
    finish_combat(&mut g, 0);
    g.state.players[1].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)].into();
    g.state.players[1].move_points = 0;
    apply_enumerated_for(&mut g.state, &mut g.undo, 1, |a| matches!(a, LegalAction::EndTurn));
    assert!(!is_location_liberated(&g.state, POS));
}

#[test]
fn multi_player_level_sharing_splits_shields_and_fame_while_deferring_marker() {
    // Level-5 Dark Crusader (Armor 4, no resistances) + 2 accompanying tokens.
    let mut g = game(5, 2, None);
    let p0_id = g.state.players[0].id.clone();
    let p1_id = g.state.players[1].id.clone();
    let p0_fame_before = g.state.players[0].fame;
    let p1_fame_before = g.state.players[1].fame;
    agree(&mut g);

    // P0 marks level 5 (+3 Fame), marker stays at 5.
    enter(&mut g, 0);
    ranged_fire_at_leader(&mut g, 0, 4);
    assert_eq!(g.state.players[0].fame, p0_fame_before + 3);
    finish_combat(&mut g, 0);
    assert_eq!(g.state.faction_leaders[&DarkCrusaders].current_level, 5);
    assert!(!g.state.faction_leaders[&DarkCrusaders].defeated);

    // P1 still sees frozen level 5 (Armor 4), marks levels 4 and 3 (+6 Fame).
    enter(&mut g, 1);
    ranged_fire_at_leader(&mut g, 1, 8);
    assert_eq!(g.state.players[1].fame, p1_fame_before + 6);
    finish_combat(&mut g, 1);

    // After the final participant finishes, marker drops to 2 and both withdraw.
    let leader = &g.state.faction_leaders[&DarkCrusaders];
    assert_eq!(leader.current_level, 2);
    assert!(!leader.defeated);
    assert_eq!(leader.marked_levels.get(&5), Some(&p0_id));
    assert_eq!(leader.marked_levels.get(&4), Some(&p1_id));
    assert_eq!(leader.marked_levels.get(&3), Some(&p1_id));
    assert_eq!(g.state.players[0].position, Some(g.origins[0]));
    assert_eq!(g.state.players[1].position, Some(g.origins[1]));
    // Invitees keep their flipped Round Order token; initiator does not.
    assert!(!g.state.players[0].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(g.state.players[1].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
}

#[test]
fn summon_only_level_falls_back_to_regular_enemies_when_faction_pile_exhausted() {
    let mut g = game(4, 0, None);
    // Exhaust all Dark Crusaders green tokens (both sorted faction piles and mixed piles)
    // so the summon draw must fall back to regular non-faction green enemies.
    if let Some(pile) = g.state.enemy_tokens.faction_piles.get_mut(&DarkCrusaders) {
        pile.green_draw.clear();
        pile.green_discard.clear();
    }
    let keep_non_crusader = |token: &EnemyTokenId| {
        let id = mk_data::enemy_piles::enemy_id_from_token(token);
        mk_data::enemies::get_enemy(&id)
            .is_none_or(|d| d.faction != Some(DarkCrusaders))
    };
    g.state.enemy_tokens.green_draw.retain(keep_non_crusader);
    g.state.enemy_tokens.green_discard.retain(keep_non_crusader);
    agree(&mut g);
    enter(&mut g, 0);
    end_phase(&mut g, 0);
    let combat = g.state.combat.as_ref().unwrap();
    let summoned: Vec<_> = combat.enemies.iter().filter(|e| e.is_summoned()).collect();
    assert_eq!(summoned.len(), 2);
    for enemy in summoned {
        let def = mk_data::enemies::get_enemy(enemy.enemy_id.as_str()).unwrap();
        assert_eq!(def.color, EnemyColor::Green);
        assert_eq!(def.faction, None, "must fall back to regular non-faction green enemy");
    }
    finish_combat(&mut g, 0);
}

#[test]
fn necropolis_overlay_costs_two_move_and_step_8_hands_spell_reward_to_initiator() {
    let mut g = liberation_game(0);
    // Underlying Hills terrain costs 3, but the Necropolis overlay fixes entry cost at 2.
    g.state.map.hexes.get_mut(&POS.key()).unwrap().terrain = Terrain::Hills;
    g.state.map.overlay_tiles.insert(
        POS.key(),
        mk_types::state::OverlayTile {
            coord: POS,
            overlay_type: OverlayTileType::Necropolis,
        },
    );
    agree(&mut g);

    g.state.players[0].move_points = 2;
    let legal = crate::legal_actions::enumerate_legal_actions(&g.state, 0);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, cost: 2 } if *target == POS)));
    apply_enumerated_for(&mut g.state, &mut g.undo, 0, |a| {
        matches!(a, LegalAction::Move { target, cost: 2 } if *target == POS)
    });
    ranged_fire_at_leader(&mut g, 0, 40);
    finish_combat(&mut g, 0);

    // P1 skips via exhaustion; Step 8 hands control + Spell reward directly to initiator P0.
    g.state.players[1].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)].into();
    g.state.players[1].move_points = 0;
    apply_enumerated_for(&mut g.state, &mut g.undo, 1, |a| matches!(a, LegalAction::EndTurn));

    assert!(is_location_liberated(&g.state, POS));
    assert!(!g.state.players[0].pending.has_active());
    assert!(g.state.players[0].pending.deferred.iter().any(|d| matches!(
        d,
        mk_types::pending::DeferredPending::Rewards(r) if !r.is_empty()
    )));
    apply_enumerated_for(&mut g.state, &mut g.undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert!(g.state.players[0].pending.has_active());
    let p0_legal = crate::legal_actions::enumerate_legal_actions(&g.state, 0);
    assert!(
        p0_legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::SelectReward { .. })),
        "initiator must be able to claim the Necropolis Spell reward in Step 8: {:?}",
        p0_legal.actions
    );
}

#[test]
fn pre_move_rampaging_challenge_and_undo_keep_leader_state_consistent() {
    let mut g = game(2, 0, None);
    let ramp_pos = POS
        .neighbors()
        .into_iter()
        .find(|n| !g.origins.contains(n))
        .unwrap();
    let mut ramp_hex = HexState {
        coord: ramp_pos,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        rampaging_enemies: arrayvec::ArrayVec::new(),
        enemies: arrayvec::ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    ramp_hex
        .rampaging_enemies
        .push(RampagingEnemyType::OrcMarauder);
    ramp_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    g.state.map.hexes.insert(ramp_pos.key(), ramp_hex);

    agree(&mut g);
    // Challenge adjacent rampaging hex in Pre-Move, then undo it, then challenge again and enter.
    apply_enumerated_for(&mut g.state, &mut g.undo, 0, |a| {
        matches!(a, LegalAction::ChallengeRampaging { hex } if *hex == ramp_pos)
    });
    assert_eq!(
        g.state.cooperative_assault.as_ref().unwrap().participants[0]
            .challenged_rampaging_hexes,
        vec![ramp_pos]
    );
    apply_enumerated_for(&mut g.state, &mut g.undo, 0, |a| {
        matches!(a, LegalAction::Undo)
    });
    assert!(
        g.state.cooperative_assault.as_ref().unwrap().participants[0]
            .challenged_rampaging_hexes
            .is_empty()
    );
    apply_enumerated_for(&mut g.state, &mut g.undo, 0, |a| {
        matches!(a, LegalAction::ChallengeRampaging { hex } if *hex == ramp_pos)
    });
    enter(&mut g, 0);

    // Combat entry is an irreversible checkpoint and includes both the leader and the rampager.
    assert!(!g.undo.can_undo());
    let combat = g.state.combat.as_ref().unwrap();
    assert_eq!(combat.enemies.len(), 2);
    assert!(combat.enemies.iter().any(|e| e.is_faction_leader()));
    assert!(combat.enemies.iter().any(|e| !e.is_required_for_conquest));
}

#[test]
fn combat_search_key_distinguishes_exhausted_leader_ids() {
    use crate::combat_search::combat_transposition_key;

    let mut g = game(2, 0, None);
    agree(&mut g);
    enter(&mut g, 0);
    let leader_id = leader_instance(&g.state);
    let mut exhausted = g.state.clone();
    exhausted
        .combat
        .as_mut()
        .unwrap()
        .exhausted_leader_ids
        .insert(leader_id);
    assert_ne!(
        combat_transposition_key(&g.state),
        combat_transposition_key(&exhausted)
    );
}

#[test]
fn fortified_leader_space_incurs_reputation_penalty_on_entry() {
    let mut g = game(2, 0, Some(SiteType::Keep));
    let rep_before = g.state.players[0].reputation;
    agree(&mut g);
    enter(&mut g, 0);
    assert!(g.state.combat.as_ref().unwrap().is_at_fortified_site);
    assert_eq!(g.state.players[0].reputation, rep_before - 1);
}

#[test]
fn clearing_a_leader_guarded_mage_tower_conquers_it_and_grants_spell_to_initiator() {
    let mut g = game(1, 0, Some(SiteType::MageTower));
    let p0_id = g.state.players[0].id.clone();
    agree(&mut g);
    enter(&mut g, 0);
    // Fortified site blocks plain Ranged; use Siege Fire to defeat the leader in RangedSiege.
    let leader = leader_instance(&g.state);
    {
        let attack = &mut g.state.players[0].combat_accumulator.attack;
        attack.siege = 40;
        attack.siege_elements.fire = 40;
    }
    let eligible = eligible_attack_targets(
        g.state.combat.as_ref().unwrap(),
        CombatType::Siege,
        &[],
        Some(p0_id.as_str()),
    );
    let index = eligible.iter().position(|id| *id == leader).expect("leader siege-targetable");
    let epoch = g.state.action_epoch;
    apply_legal_action(&mut g.state, &mut g.undo, 0, &LegalAction::SubsetSelect { index }, epoch)
        .unwrap();
    if g.state.players[0].pending.has_active() {
        let epoch = g.state.action_epoch;
        apply_legal_action(&mut g.state, &mut g.undo, 0, &LegalAction::SubsetConfirm, epoch)
            .unwrap();
    }
    let epoch = g.state.action_epoch;
    apply_legal_action(&mut g.state, &mut g.undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    finish_combat(&mut g, 0);

    // Intermediate state: not conquered until the final participant finishes.
    let hex_mid = &g.state.map.hexes[&POS.key()];
    assert!(!hex_mid.site.as_ref().unwrap().is_conquered);
    assert!(hex_mid.shield_tokens.is_empty());

    // Final invitee skips via exhaustion; initiator conquers the Mage Tower and gets its Spell.
    g.state.players[1].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)].into();
    g.state.players[1].move_points = 0;
    apply_enumerated_for(&mut g.state, &mut g.undo, 1, |a| matches!(a, LegalAction::EndTurn));

    let hex_after = &g.state.map.hexes[&POS.key()];
    let site = hex_after.site.as_ref().unwrap();
    assert!(site.is_conquered);
    assert_eq!(site.owner.as_ref(), Some(&p0_id));
    assert_eq!(hex_after.shield_tokens, vec![p0_id]);
    assert!(!g.state.players[0].pending.has_active());
    assert!(g.state.players[0].pending.deferred.iter().any(|d| matches!(
        d,
        mk_types::pending::DeferredPending::Rewards(r) if !r.is_empty()
    )));
    apply_enumerated_for(&mut g.state, &mut g.undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert!(g.state.players[0].pending.has_active());
    let p0_legal = crate::legal_actions::enumerate_legal_actions(&g.state, 0);
    assert!(p0_legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::SelectReward { .. })));
}

#[test]
fn issue_1883_proposer_can_play_move_cards_in_coop_faction_leader_pre_move() {
    use mk_data::cards::{CARD_MARCH, CARD_STAMINA};

    let mut g = game(1, 2, None);
    g.state.time_of_day = TimeOfDay::Day;
    g.state.map.hexes.get_mut(&POS.key()).unwrap().terrain = Terrain::Forest;
    g.state.source.dice.clear();
    g.state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)].into();
    g.state.players[0].crystals.green = 1;
    g.state.players[0].crystals.blue = 1;

    agree(&mut g);
    assert!(g.state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(crate::cooperative_assault::is_in_cooperative_pre_move(&g.state, 0));

    let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&g.state, 0, &g.undo);
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
    )));
    let march_powered = legal
        .actions
        .iter()
        .find(|a| matches!(
            a,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, .. } if card_id.as_str() == CARD_MARCH
        ))
        .cloned()
        .expect("Proposer must be offered Powered March in Faction Leader Pre-Move");
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { hand_index: 1, card_id } if card_id.as_str() == CARD_STAMINA
    )));
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { hand_index: 1, card_id, .. } if card_id.as_str() == CARD_STAMINA
    )));

    crate::action_pipeline::apply_checked_action(
        &mut g.state,
        &mut g.undo,
        0,
        &march_powered,
        legal.epoch,
    )
    .expect("Executing Powered March in Faction Leader Pre-Move must succeed");
    assert_eq!(g.state.players[0].move_points, 4);

    let legal_after = crate::legal_actions::enumerate_legal_actions_with_undo(&g.state, 0, &g.undo);
    let move_action = legal_after
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, cost } if *target == POS && *cost == 3))
        .cloned()
        .expect("Proposer must be able to enter Forest Faction Leader hex for 3 Move");
    crate::action_pipeline::apply_checked_action(
        &mut g.state,
        &mut g.undo,
        0,
        &move_action,
        legal_after.epoch,
    )
    .expect("Entering Faction Leader Forest hex must succeed");
    assert_eq!(g.state.players[0].position, Some(POS));
    assert!(g.state.combat.is_some());
}

#[test]
fn coop_faction_leader_invitee_receives_turn_start_effects_after_combat() {
    use mk_data::cards::{CARD_MANA_CLAIM, CARD_MARCH};
    use mk_data::tactics::TACTIC_SPARING_POWER;
    use mk_types::ids::{ModifierId, SourceDieId};
    use mk_types::legal_action::TacticDecisionData;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };
    use mk_types::pending::{ActivePending, PendingTacticDecision};
    use mk_types::state::ManaTokenSource;

    let mut g = game(1, 2, None);
    g.state.time_of_day = TimeOfDay::Day;
    g.state.turn_order = vec![g.state.players[0].id.clone(), g.state.players[1].id.clone()];
    g.state.current_player_index = 0;

    for origin in g.origins {
        g.state.map.hexes.insert(
            origin.key(),
            HexState {
                coord: origin,
                terrain: Terrain::Plains,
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
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies: arrayvec::ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }
    g.state.players[0].pure_mana.clear();
    let p1_id = g.state.players[1].id.clone();
    g.state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("fl_test_mana_claim"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_CLAIM),
            player_id: p1_id.clone(),
        },
        duration: ModifierDuration::Round,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ManaClaimSustained {
            color: BasicManaColor::Blue,
            claimed_die_id: SourceDieId::from("fl_test_claimed_die"),
        },
        created_at_round: 1,
        created_by_player_id: p1_id,
    });
    g.state.players[1].pure_mana.clear();
    g.state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    g.state.players[1]
        .flags
        .remove(PlayerFlags::TACTIC_FLIPPED | PlayerFlags::SPARING_POWER_USED_THIS_TURN);
    g.state.players[1].deck = vec![CardId::from(CARD_MARCH)];
    g.state.players[1].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::ManaSteal,
    ));
    g.state.players[1].pending.stashed_turn_start_pending = None;

    let initial_turn = g.state.turn_number;
    agree(&mut g);
    assert_eq!(g.state.turn_number, initial_turn);
    assert!(g.state.players[0].pure_mana.is_empty());

    enter(&mut g, 0);
    finish_combat(&mut g, 0);

    assert_eq!(g.state.turn_number, initial_turn + 1);
    assert!(g.state.players[0].pure_mana.is_empty());
    assert!(
        !g.state.players[0]
            .flags
            .contains(PlayerFlags::TOOK_TURN_IN_ADVANCE)
    );
    assert_eq!(
        g.state.players[1]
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
        g.state.players[1].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
    ));
    assert!(matches!(
        g.state.players[1]
            .pending
            .stashed_turn_start_pending
            .as_deref(),
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));

    let epoch = g.state.action_epoch;
    crate::action_pipeline::apply_checked_action(
        &mut g.state,
        &mut g.undo,
        1,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerStash,
        },
        epoch,
    )
    .unwrap();
    g.state.players[1].move_points = 10;
    let legal = crate::legal_actions::enumerate_legal_actions(&g.state, 1);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == POS)));
}
