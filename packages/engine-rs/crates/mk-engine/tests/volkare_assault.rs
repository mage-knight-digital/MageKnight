//! Integration tests for Player-Initiated Volkare Assault & Forced Withdrawal (#490):
//! - Move-to-assault dispatch (`LegalAction::Move`) without Reputation loss, `move_points = 0`,
//!   irreversible undo checkpoint, and `Heroes` 2-Influence assault gating
//! - `Underground Attack` (`CARD_UNDERGROUND_TRAVEL` powered) ignoring walls, rampagers, and
//!   site + wall fortification
//! - Provoked rampaging enemies kept separate from Volkare's army
//! - Fortification stacking across open Plains, `VolkaresCamp`, fortified sites, walls, and
//!   printed `Fortified` (`None` / `Single` / `Double` / `Triple`)
//! - Free failed-assault return vs. end-of-turn Forced Withdrawal (multi-step unsafe trail,
//!   post-combat actions before `EndTurn`, `TerrainSafe`, `Mist Form` non-immunity,
//!   `Banner of Protection` eligibility, co-located Hero, and `Space Bending` over walls)
//! - Volkare standing on unconquered fortified sites / rival-owned Keeps bypassing site assault
//!   and PvP Keep blocks without conquering the underlying site

use mk_data::{
    cards::{
        CARD_BANNER_OF_PROTECTION, CARD_MARCH, CARD_MIST_FORM, CARD_MOUNTAIN_LORE,
        CARD_SPACE_BENDING, CARD_TRANQUILITY, CARD_UNDERGROUND_TRAVEL, CARD_WOUND,
    },
    enemies::{ENEMY_DIGGERS, ENEMY_GUARDSMEN, ENEMY_PROWLERS},
    enemy_piles::format_enemy_token_id,
    scenarios::{
        full_cooperation_2p, solo_conquest, SCENARIO_FULL_COOPERATION_2P, SCENARIO_SOLO_CONQUEST,
    },
    skills::{SKILL_GOLDYX_FLIGHT, SKILL_WOLFHAWK_KNOW_YOUR_PREY},
    units::UNIT_HEROES,
};
use mk_engine::{
    action_pipeline::{apply_checked_action, apply_legal_action},
    client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo,
    movement::{is_safe_space, place_overlay_tile},
    setup::{create_multiplayer_game, create_solo_game_with_scenario, create_two_player_game},
    undo::UndoStack,
    volkare::spawn_volkare,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatContext, CombatPhase, CombatType, EnemyColor, Hero, ManaColor,
        OverlayTileType, RampagingEnemyType, RoundPhase, SidewaysAs, SiteType, Terrain, TileId,
        UnitState,
    },
    hex::{HexCoord, HexEdge},
    ids::{CardId, EnemyTokenId, SkillId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    pending::{ActivePending, RampagingChallengeOrigin},
    state::{
        CombatEnemyOrigin, GameState, HexEnemy, HexState, ManaToken, ManaTokenSource, PlayerFlags,
        PlayerUnit, Site, VolkareArmyState, VolkareMovementMode,
    },
};

const UNIT_INSTANCE_HEROES: &str = "unit_heroes_0";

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

fn setup_solo_flat_map(hero: Hero) -> (GameState, UndoStack) {
    let mut state =
        create_solo_game_with_scenario(42, hero, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    state.dummy_player = None;
    state.dummy_player_tactic = None;
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;

    let origin = HexCoord::new(0, 0);
    state.players[0].position = Some(origin);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    state.players[0].discard.clear();
    state.source.dice.clear();
    state.players[0].move_points = 0;
    state.players[0].influence_points = 0;
    state.players[0].reputation = 0;
    state.players[0].flags = PlayerFlags::empty();
    state.combat = None;
    state.map.walls.clear();
    state.map.hexes.clear();

    for q in -2..=4 {
        for r in -2..=2 {
            let coord = HexCoord::new(q, r);
            state
                .map
                .hexes
                .insert(coord.key(), make_hex(coord, Terrain::Plains, None));
        }
    }

    (state, UndoStack::new())
}

fn place_volkare(state: &mut GameState, coord: HexCoord, tokens: Vec<HexEnemy>) {
    spawn_volkare(state, Some(coord), VolkareMovementMode::Static);
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState { level: 4, tokens });
}

fn place_rampaging_orc(state: &mut GameState, coord: HexCoord, enemy_id: &str, copy: u32) {
    let hex = state.map.hexes.get_mut(&coord.key()).expect("hex exists");
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(hex_enemy(enemy_id, copy, EnemyColor::Green, true));
}

fn give_mana(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn add_heroes_unit(state: &mut GameState) {
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INSTANCE_HEROES),
        unit_id: UnitId::from(UNIT_HEROES),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

fn apply_for(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: LegalAction) {
    let epoch = state.action_epoch;
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(&action),
        "expected {action:?} to be legal in {:?}",
        legal.actions
    );
    apply_checked_action(state, undo, player_idx, &action, epoch)
        .expect("checked action should succeed");
}

fn apply(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    apply_for(state, undo, 0, action);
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

fn can_target_enemy_with(
    state: &GameState,
    undo: &UndoStack,
    attack_type: CombatType,
    enemy_instance_id: &str,
) -> bool {
    let mut clone = state.clone();
    let acc = &mut clone.players[0].combat_accumulator.attack;
    acc.ranged = 0;
    acc.ranged_elements.physical = 0;
    acc.siege = 0;
    acc.siege_elements.physical = 0;
    acc.normal = 0;
    acc.normal_elements.physical = 0;
    match attack_type {
        CombatType::Ranged => {
            acc.ranged = 20;
            acc.ranged_elements.physical = 20;
        }
        CombatType::Siege => {
            acc.siege = 20;
            acc.siege_elements.physical = 20;
        }
        CombatType::Melee => {
            acc.normal = 20;
            acc.normal_elements.physical = 20;
        }
    }

    let client = to_client_state(&clone, &clone.players[0].id);
    let eligible = client
        .combat
        .as_ref()
        .and_then(|c| c.eligible_attack_targets.as_ref());
    let Some(idx) = eligible.and_then(|ids| ids.iter().position(|id| id.as_str() == enemy_instance_id))
    else {
        return false;
    };

    let legal = enumerate_legal_actions_with_undo(&clone, 0, undo);
    let select = LegalAction::SubsetSelect { index: idx };
    if !legal.actions.contains(&select) {
        return false;
    }
    let mut trial = clone;
    let mut trial_undo = UndoStack::new();
    let epoch = trial.action_epoch;
    if apply_checked_action(&mut trial, &mut trial_undo, 0, &select, epoch).is_err() {
        return false;
    }
    let legal_after = enumerate_legal_actions_with_undo(&trial, 0, &trial_undo);
    if legal_after.actions.contains(&LegalAction::ResolveAttack) {
        return true;
    }
    let confirm = LegalAction::SubsetConfirm;
    if !legal_after.actions.contains(&confirm) {
        return false;
    }
    let epoch = trial.action_epoch;
    if apply_checked_action(&mut trial, &mut trial_undo, 0, &confirm, epoch).is_err() {
        return false;
    }
    enumerate_legal_actions_with_undo(&trial, 0, &trial_undo)
        .actions
        .contains(&LegalAction::ResolveAttack)
}

fn kill_enemy_in_current_phase(
    state: &mut GameState,
    undo: &mut UndoStack,
    enemy_instance_id: &str,
) {
    let client = to_client_state(state, &state.players[0].id);
    let idx = client
        .combat
        .as_ref()
        .and_then(|c| c.eligible_attack_targets.as_ref())
        .and_then(|ids| ids.iter().position(|id| id.as_str() == enemy_instance_id))
        .expect("target must be eligible");
    apply(state, undo, LegalAction::SubsetSelect { index: idx });
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    if legal.actions.contains(&LegalAction::SubsetConfirm) {
        apply(state, undo, LegalAction::SubsetConfirm);
    }
    apply(state, undo, LegalAction::ResolveAttack);
}

fn skip_remaining_combat_phases(state: &mut GameState, undo: &mut UndoStack) {
    while state.combat.is_some() {
        apply(state, undo, LegalAction::EndCombatPhase);
    }
}

fn count_all_wounds(state: &GameState, player_idx: usize) -> usize {
    let p = &state.players[player_idx];
    p.hand
        .iter()
        .chain(p.discard.iter())
        .chain(p.deck.iter())
        .chain(p.play_area.iter())
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

// =============================================================================
// 1. Basic Volkare Assault Initiation
// =============================================================================

#[test]
fn volkare_assault_via_move_sets_assault_and_zeroes_move_points_without_rep_loss() {
    let (mut state, mut undo) = setup_solo_flat_map(Hero::Norowas);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);

    place_volkare(
        &mut state,
        target,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
    );
    add_heroes_unit(&mut state);
    state.players[0].move_points = 6;
    state.players[0].reputation = 2;

    // Prior reversible action so undo stack is non-empty before moving onto Volkare.
    apply(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    assert!(undo.can_undo());

    apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });

    let combat = state
        .combat
        .as_ref()
        .expect("moving onto Volkare's space must enter combat");
    assert_eq!(combat.combat_context, CombatContext::Volkare);
    assert_eq!(combat.assault_origin, Some(origin));
    assert_eq!(combat.combat_hex_coord, Some(target));
    assert!(!combat.is_at_fortified_site);
    assert!(!combat.is_wall_fortified);

    assert_eq!(state.players[0].position, Some(target));
    assert_eq!(
        state.players[0].move_points, 0,
        "assaulting Volkare must end movement immediately"
    );
    assert_eq!(
        state.players[0].reputation, 2,
        "assaulting Volkare must incur 0 Reputation penalty"
    );
    assert!(
        !undo.can_undo(),
        "entering Volkare combat must set an irreversible undo checkpoint"
    );
    assert!(
        state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed,
        "entering Volkare combat must reveal face-down army tokens"
    );

    // Assault status (`assault_origin.is_some()`) enforces Heroes' 2-Influence cost even on Plains.
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // RangedSiege -> Block
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    let legal_no_inf = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_no_inf.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, .. }
                if unit_instance_id.as_str() == UNIT_INSTANCE_HEROES
        )),
        "Heroes must not activate during Volkare assault without 2-Influence payment"
    );
    assert!(
        !legal_no_inf
            .actions
            .contains(&LegalAction::PayHeroesAssaultInfluence)
    );

    state.players[0].influence_points = 2;
    let legal_with_inf = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal_with_inf
            .actions
            .contains(&LegalAction::PayHeroesAssaultInfluence),
        "PayHeroesAssaultInfluence must be available for Volkare assault"
    );
    apply(&mut state, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    let legal_after_pay = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_after_pay.actions.iter().any(|a| matches!(
        a,
        LegalAction::ActivateUnit { unit_instance_id, .. }
            if unit_instance_id.as_str() == UNIT_INSTANCE_HEROES
    )));
}

// =============================================================================
// 2. Underground Attack Ignores Walls, Rampagers, and Fortifications
// =============================================================================

#[test]
fn volkare_assault_with_underground_attack_ignores_fortifications_and_walls() {
    let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
    let origin = HexCoord::new(0, 0);
    let mountain = HexCoord::new(1, 0);
    let target = HexCoord::new(2, 0);
    let ramp_hex = HexCoord::new(2, -1); // common neighbor of mountain and target

    state
        .map
        .hexes
        .insert(mountain.key(), make_hex(mountain, Terrain::Mountain, None));
    state.map.hexes.insert(
        target.key(),
        make_hex(target, Terrain::Plains, Some(make_site(SiteType::Keep, false))),
    );
    place_rampaging_orc(&mut state, ramp_hex, ENEMY_PROWLERS, 2);
    state.map.walls.insert(HexEdge::new(mountain, target));
    place_volkare(
        &mut state,
        target,
        vec![
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false),
            hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false),
        ],
    );

    state.players[0].position = Some(origin);
    state.players[0].hand = vec![CardId::from(CARD_UNDERGROUND_TRAVEL)];
    give_mana(&mut state, ManaColor::Green);
    give_mana(&mut state, ManaColor::Black);
    state.time_of_day = mk_types::enums::TimeOfDay::Night;

    // Play powered Underground Travel (Underground Attack): Move 3, all terrain cost 1,
    // IgnoreRampagingProvoke, IgnoreWallCost, IgnoreFortification.
    apply(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_UNDERGROUND_TRAVEL),
            mana_color: Some(BasicManaColor::Green),
        },
    );

    // Step 1: enter Mountain at cost 1.
    assert_eq!(move_cost_for(&state, &undo, mountain), Some(1));
    apply(&mut state, &mut undo, LegalAction::Move { target: mountain, cost: 1 });
    assert_eq!(state.players[0].position, Some(mountain));

    // Step 2: cross Wall onto Volkare at Keep at cost 1 (no wall surcharge, no rampaging provoke).
    // The unprovoked adjacent OrcMarauder at (2, -1) remains optionally challengeable.
    assert_eq!(move_cost_for(&state, &undo, target), Some(1));
    apply(&mut state, &mut undo, LegalAction::Move { target, cost: 1 });
    assert!(state.combat.is_none());
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.selected_hexes.is_empty()
                && p.available_hexes == vec![ramp_hex]
                && p.origin == RampagingChallengeOrigin::VolkareAssault {
                    assault_origin: mountain,
                    target,
                }
    ));
    apply(&mut state, &mut undo, LegalAction::ConfirmRampagingChallenge);

    let combat = state.combat.as_ref().expect("Volkare combat started");
    assert_eq!(combat.combat_context, CombatContext::Volkare);
    assert!(combat.is_at_fortified_site);
    assert!(combat.is_wall_fortified);
    assert_eq!(
        combat.enemies.len(),
        3,
        "provoked rampager must be ignored by Underground Attack (only 2 troops + Volkare)"
    );

    let prowler_id = combat
        .enemies
        .iter()
        .find(|e| e.enemy_id.as_str() == ENEMY_PROWLERS)
        .unwrap()
        .instance_id
        .as_str()
        .to_string();
    let guardsmen_id = combat
        .enemies
        .iter()
        .find(|e| e.enemy_id.as_str() == ENEMY_GUARDSMEN)
        .unwrap()
        .instance_id
        .as_str()
        .to_string();

    // IgnoreFortification suppresses site + wall fortification:
    // - Non-Fortified Prowlers drop from 2x to 0x (Ranged allowed).
    // - Printed-Fortified Guardsmen drop from 3x to 1x (Siege allowed, Ranged blocked).
    assert!(
        can_target_enemy_with(&state, &undo, CombatType::Ranged, &prowler_id),
        "Underground Attack must allow Ranged against unprinted-Fortified Volkare troop at walled Keep"
    );
    assert!(
        !can_target_enemy_with(&state, &undo, CombatType::Ranged, &guardsmen_id),
        "printed Fortified ability still blocks Ranged under Underground Attack"
    );
    assert!(
        can_target_enemy_with(&state, &undo, CombatType::Siege, &guardsmen_id),
        "Underground Attack must drop printed-Fortified troop from Triple to Single (Siege allowed)"
    );
}

// =============================================================================
// 3. Provoked Rampaging Enemies Kept Separate from Volkare's Army
// =============================================================================

#[test]
fn volkare_assault_keeps_provoked_rampagers_separate() {
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let ramp_hex = HexCoord::new(1, -1); // common neighbor of origin and target

    // Part A: Defeat all VolkareTroops while leaving provoked OrcMarauder alive.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        place_rampaging_orc(&mut state, ramp_hex, ENEMY_PROWLERS, 2);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });

        let combat = state.combat.as_ref().expect("Volkare + provoked combat");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        let troop_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }))
            .expect("Volkare troop present")
            .instance_id
            .as_str()
            .to_string();
        let ramp_enemy = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == ramp_hex))
            .expect("provoked marauder present as separate MapToken");
        assert!(!ramp_enemy.is_required_for_conquest);

        // Defeat Volkare's troop in RangedSiege; provoked marauder survives -> combat continues to Block/Attack.
        state.players[0].combat_accumulator.attack.ranged = 5;
        state.players[0].combat_accumulator.attack.ranged_elements.physical = 5;
        kill_enemy_in_current_phase(&mut state, &mut undo, &troop_id);
        skip_remaining_combat_phases(&mut state, &mut undo);

        let volkare = state.volkare.as_ref().unwrap();
        assert!(volkare.is_defeated, "defeating all Volkare troops defeats Volkare even if rampager survives");
        assert_eq!(volkare.position, None);
        assert!(volkare.army.as_ref().unwrap().is_defeated());
        assert_eq!(
            state.players[0].position,
            Some(target),
            "player stays on Volkare's space upon defeating Volkare"
        );
        assert!(state.completed_combat.as_ref().unwrap().victory);
        assert_eq!(
            state.map.hexes[&ramp_hex.key()].enemies.len(),
            1,
            "surviving provoked marauder stays on its map hex"
        );
        assert_eq!(state.players[0].reputation, 0);
    }

    // Part B: Defeat ONLY the provoked OrcMarauder while leaving Volkare's troop alive.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        place_rampaging_orc(&mut state, ramp_hex, ENEMY_PROWLERS, 2);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });

        let ramp_id = state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == ramp_hex))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();

        state.players[0].combat_accumulator.attack.ranged = 5;
        state.players[0].combat_accumulator.attack.ranged_elements.physical = 5;
        kill_enemy_in_current_phase(&mut state, &mut undo, &ramp_id);
        skip_remaining_combat_phases(&mut state, &mut undo);

        let volkare = state.volkare.as_ref().unwrap();
        assert!(!volkare.is_defeated);
        assert_eq!(volkare.position, Some(target));
        assert_eq!(volkare.army.as_ref().unwrap().remaining_count(), 1);
        assert_eq!(
            state.players[0].position,
            Some(origin),
            "killing only provoked rampager fails Volkare assault and withdraws player to origin"
        );
        assert!(!state.completed_combat.as_ref().unwrap().victory);
        assert!(
            state.map.hexes[&ramp_hex.key()].enemies.is_empty(),
            "cleared rampager must be removed from map hex"
        );
        assert!(state.map.hexes[&ramp_hex.key()].rampaging_enemies.is_empty());
        assert_eq!(
            state.players[0].reputation, 1,
            "clearing provoked OrcMarauder must award its +1 Reputation bonus"
        );
    }
}

// =============================================================================
// 4. Fortification Rules (Open / VolkaresCamp / Fortified Site / Wall / Triple)
// =============================================================================

#[test]
fn volkare_assault_fortified_at_fortified_site_and_across_wall() {
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);

    // Helper: assault Volkare at `target` with (optional site, optional wall) and check
    // Ranged / Siege targeting for a non-Fortified troop (`ENEMY_PROWLERS`) and a
    // printed-Fortified troop (`ENEMY_DIGGERS`).
    let run_case = |site: Option<Site>,
                    walled: bool,
                    expected_site_fort: bool,
                    expected_wall_fort: bool,
                    prowler_ranged: bool,
                    prowler_siege: bool,
                    digger_ranged: bool,
                    digger_siege: bool| {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Wolfhawk);
        state.players[0]
            .skills
            .push(SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY));
        state
            .map
            .hexes
            .insert(target.key(), make_hex(target, Terrain::Plains, site));
        if walled {
            state.map.walls.insert(HexEdge::new(origin, target));
        }
        place_volkare(
            &mut state,
            target,
            vec![
                hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false),
                hex_enemy(ENEMY_DIGGERS, 1, EnemyColor::Green, false),
            ],
        );
        let expected_cost = if walled { 3 } else { 2 };
        state.players[0].move_points = expected_cost;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: expected_cost });
        let combat = state.combat.as_ref().expect("Volkare combat");
        assert_eq!(combat.is_at_fortified_site, expected_site_fort);
        assert_eq!(combat.is_wall_fortified, expected_wall_fort);

        let prowler_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_PROWLERS)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        let digger_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_DIGGERS)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();

        assert_eq!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &prowler_id),
            prowler_ranged
        );
        assert_eq!(
            can_target_enemy_with(&state, &undo, CombatType::Siege, &prowler_id),
            prowler_siege
        );
        assert_eq!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &digger_id),
            digger_ranged
        );
        assert_eq!(
            can_target_enemy_with(&state, &undo, CombatType::Siege, &digger_id),
            digger_siege
        );
        (state, undo, digger_id)
    };

    // Open Plains (no wall): Prowlers 0x (Ranged ok), Diggers 1x (Siege ok).
    run_case(None, false, false, false, true, true, false, true);

    // VolkaresCamp (no wall): fortified == false -> Prowlers 0x, Diggers 1x.
    run_case(
        Some(make_site(SiteType::VolkaresCamp, false)),
        false,
        false,
        false,
        true,
        true,
        false,
        true,
    );

    // Conquered Keep (no wall): still fortified for Volkare -> Prowlers 1x, Diggers 2x.
    run_case(
        Some(make_site(SiteType::Keep, true)),
        false,
        true,
        false,
        false,
        true,
        false,
        false,
    );

    // Unconquered MageTower (no wall): Prowlers 1x, Diggers 2x.
    run_case(
        Some(make_site(SiteType::MageTower, false)),
        false,
        true,
        false,
        false,
        true,
        false,
        false,
    );

    // Open Plains across a Wall: Prowlers 1x (Siege ok), Diggers 2x.
    run_case(None, true, false, true, false, true, false, false);

    // VolkaresCamp across a Wall: Prowlers 1x (Siege ok), Diggers 2x.
    run_case(
        Some(make_site(SiteType::VolkaresCamp, false)),
        true,
        false,
        true,
        false,
        true,
        false,
        false,
    );

    // City across a Wall: Prowlers 2x (Ranged & Siege blocked), Diggers 3x (Triple!).
    let (mut state, mut undo, digger_id) = run_case(
        Some(make_site(SiteType::City, false)),
        true,
        true,
        true,
        false,
        false,
        false,
        false,
    );

    // Stripping printed Fortified from Triple-fortified Diggers via Know Your Prey still
    // leaves Double fortification (site + wall), so Siege remains blocked.
    // (Prowlers has no strippable ability and Volkare is immune, so Diggers is the sole target.)
    let skill_id = SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY);
    apply(&mut state, &mut undo, LegalAction::UseSkill { skill_id });
    while state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert!(
        !can_target_enemy_with(&state, &undo, CombatType::Siege, &digger_id),
        "stripping printed Fortified on Triple-fortified Volkare troop must still leave Double"
    );
}

// =============================================================================
// 5. Failed Assault Return & Multi-Step Forced Withdrawal (Edge Case #2)
// =============================================================================

#[test]
fn volkare_failed_assault_returns_to_safe_origin_free_and_unsafe_triggers_forced_withdrawal() {
    // Part A: Safe Plains origin -> free return (0 wounds), EndTurn stays on origin (0 wounds).
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let origin = HexCoord::new(0, 0);
        let target = HexCoord::new(1, 0);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;
        // Take no combat wounds by defeating no one? Prevent combat wounds via Mist Form / armor?
        // Actually Prowlers attacks for 4 and Volkare attacks for 6 -> wounds happen in AssignDamage,
        // so measure wounds AFTER combat ends vs AFTER EndTurn to isolate Forced Withdrawal wounds!
        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        skip_remaining_combat_phases(&mut state, &mut undo);

        assert_eq!(state.players[0].position, Some(origin));
        let wounds_after_combat = count_all_wounds(&state, 0);
        apply(&mut state, &mut undo, LegalAction::EndTurn);
        assert_eq!(state.players[0].position, Some(origin));
        assert_eq!(
            count_all_wounds(&state, 0),
            wounds_after_combat,
            "returning to safe Plains origin must incur 0 Forced Withdrawal wounds at EndTurn"
        );
    }

    // Part B (Edge Case #2): Plains -> Mountain1 -> Mountain2 -> Volkare.
    // Free return pops Volkare (0 extra wounds), post-combat actions remain playable on Mountain2,
    // Mist Form WOUND_IMMUNITY_ACTIVE does NOT block Forced Withdrawal, and EndTurn backtracks
    // Mountain2 -> Mountain1 -> Plains for EXACTLY 2 Forced Withdrawal wounds (not 3).
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let plains = HexCoord::new(0, 0);
        let mtn1 = HexCoord::new(1, 0);
        let mtn2 = HexCoord::new(2, 0);
        let volkare_hex = HexCoord::new(3, 0);

        state
            .map
            .hexes
            .insert(mtn1.key(), make_hex(mtn1, Terrain::Mountain, None));
        state
            .map
            .hexes
            .insert(mtn2.key(), make_hex(mtn2, Terrain::Mountain, None));
        place_volkare(
            &mut state,
            volkare_hex,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );

        state.players[0].hand = vec![
            CardId::from(CARD_UNDERGROUND_TRAVEL),
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_WOUND),
        ];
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
        apply(&mut state, &mut undo, LegalAction::Move { target: mtn1, cost: 1 });
        apply(&mut state, &mut undo, LegalAction::Move { target: mtn2, cost: 1 });
        apply(
            &mut state,
            &mut undo,
            LegalAction::Move {
                target: volkare_hex,
                cost: 1,
            },
        );
        assert_eq!(
            state.players[0].turn_move_history,
            vec![plains, mtn1, mtn2, volkare_hex]
        );

        // Advance to Block and block all enemy attacks so Hero takes 0 combat wounds
        // (staying un-knocked-out and preserving Tranquility for post-combat healing).
        apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // RangedSiege -> Block
        let block_targets: Vec<(mk_types::ids::CombatInstanceId, usize)> = state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .map(|e| (e.instance_id.clone(), 0usize))
            .collect();
        for (enemy_instance_id, attack_index) in block_targets {
            state.players[0].combat_accumulator.block = 30;
            state.players[0].combat_accumulator.block_elements.cold_fire = 30;
            apply(
                &mut state,
                &mut undo,
                LegalAction::DeclareBlock {
                    enemy_instance_id,
                    attack_index,
                },
            );
        }
        skip_remaining_combat_phases(&mut state, &mut undo);

        // Free return places player on mtn2 (NOT immediately backtracked!) with 0 return wounds
        // and pops volkare_hex from turn_move_history.
        assert_eq!(state.players[0].position, Some(mtn2));
        assert_eq!(state.players[0].turn_move_history, vec![plains, mtn1, mtn2]);
        assert_eq!(
            count_all_wounds(&state, 0),
            1,
            "free withdrawal from Volkare must add 0 wounds (only the pre-existing wound remains)"
        );

        // Player can still play post-combat healing cards before EndTurn (Tranquility Heal 1).
        let tranq_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_TRANQUILITY)
            .expect("Tranquility in hand");
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: tranq_idx,
                card_id: CardId::from(CARD_TRANQUILITY),
            },
        );
        // Resolve Tranquility choice 0 (Heal 1) to heal the pre-existing wound down to 0.
        if state.players[0].pending.has_active() {
            apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        }
        assert_eq!(
            count_all_wounds(&state, 0),
            0,
            "post-combat healing on unsafe mtn2 must succeed before EndTurn Forced Withdrawal"
        );

        // Mist Form's WOUND_IMMUNITY_ACTIVE must NOT block Forced Withdrawal wounds.
        state.players[0]
            .flags
            .insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        // Activate Banner of Protection so we can also confirm Forced Withdrawal wounds are
        // recorded in `wounds_received_this_turn.hand` and trigger BannerProtectionChoice.
        state.players[0].wounds_received_this_turn.hand = 0;
        state.players[0].wounds_received_this_turn.discard = 0;
        state.players[0]
            .flags
            .insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);

        apply(&mut state, &mut undo, LegalAction::EndTurn);

        // EndTurn paused at BannerProtectionChoice right after Forced Withdrawal!
        assert_eq!(
            state.players[0].position,
            Some(plains),
            "Forced Withdrawal must backtrack mtn2 -> mtn1 -> plains"
        );
        assert_eq!(
            count_all_wounds(&state, 0),
            2,
            "Forced Withdrawal must add exactly 2 wounds (mtn2->mtn1 and mtn1->plains, not 3)"
        );
        assert_eq!(
            state.players[0].wounds_received_this_turn.hand, 2,
            "Forced Withdrawal wounds must increment wounds_received_this_turn.hand"
        );
        assert!(
            state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
            "WOUND_IMMUNITY_ACTIVE must not be consumed by Forced Withdrawal"
        );

        // Decline Banner of Protection removal so the turn completes and resets turn_move_history.
        apply(
            &mut state,
            &mut undo,
            LegalAction::ResolveBannerProtection {
                remove_all: false,
            },
        );
        assert!(
            state.players[0].turn_move_history.is_empty(),
            "turn_move_history must clear on turn reset"
        );
    }

    // Part C: Same unsafe Mountain path WITH Mountain Lore powered (TerrainSafe(Mountain))
    // prevents Forced Withdrawal at EndTurn.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let mtn = HexCoord::new(1, 0);
        let volkare_hex = HexCoord::new(2, 0);

        state
            .map
            .hexes
            .insert(mtn.key(), make_hex(mtn, Terrain::Mountain, None));
        place_volkare(
            &mut state,
            volkare_hex,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );

        state.players[0].hand = vec![
            CardId::from(CARD_MOUNTAIN_LORE),
            CardId::from(CARD_MARCH),
        ];
        give_mana(&mut state, ManaColor::Green);

        // Mountain Lore powered grants Move 5, Mountain cost 5, TerrainSafe(Mountain).
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_MOUNTAIN_LORE),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
        );
        apply(&mut state, &mut undo, LegalAction::Move { target: mtn, cost: 5 });
        apply(
            &mut state,
            &mut undo,
            LegalAction::Move {
                target: volkare_hex,
                cost: 2,
            },
        );
        skip_remaining_combat_phases(&mut state, &mut undo);
        assert_eq!(state.players[0].position, Some(mtn));
        assert!(is_safe_space(&state, 0, mtn));

        let wounds_after_combat = count_all_wounds(&state, 0);
        apply(&mut state, &mut undo, LegalAction::EndTurn);

        assert_eq!(
            state.players[0].position,
            Some(mtn),
            "TerrainSafe(Mountain) must prevent Forced Withdrawal at EndTurn"
        );
        assert_eq!(count_all_wounds(&state, 0), wounds_after_combat);
    }
}

// =============================================================================
// 6. Volkare Defeated Removes Figure & Keeps Player on Space
// =============================================================================

#[test]
fn volkare_defeated_removes_figure_and_keeps_player_on_space() {
    let (mut state, mut undo) = setup_solo_flat_map(Hero::Goldyx);
    let target = HexCoord::new(1, 0);
    place_volkare(
        &mut state,
        target,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
    );
    state.players[0].move_points = 4;

    apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
    let troop_id = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }))
        .unwrap()
        .instance_id
        .as_str()
        .to_string();

    state.players[0].combat_accumulator.attack.ranged = 5;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 5;
    kill_enemy_in_current_phase(&mut state, &mut undo, &troop_id);
    // RangedSiege wipeout of all Volkare troops skips personal attack and ends combat on phase advance.
    skip_remaining_combat_phases(&mut state, &mut undo);

    let volkare = state.volkare.as_ref().unwrap();
    assert!(volkare.is_defeated);
    assert_eq!(volkare.position, None);
    assert!(volkare.army.as_ref().unwrap().is_defeated());
    assert_eq!(state.players[0].position, Some(target));
    assert!(state.completed_combat.as_ref().unwrap().victory);
    assert!(is_safe_space(&state, 0, target));

    // Ending turn on Volkare's safe space keeps the player there with 0 Forced Withdrawal wounds.
    apply(&mut state, &mut undo, LegalAction::EndTurn);
    assert_eq!(state.players[0].position, Some(target));
    assert_eq!(count_all_wounds(&state, 0), 0);
}

// =============================================================================
// 7. Edge Case #1: Volkare on Unconquered Keep / City & Rival-Owned Keep Bypass
// =============================================================================

#[test]
fn volkare_on_unconquered_fortified_site_and_rival_keep_bypasses_site_assault_and_pvp() {
    // Part A: Unconquered Keep occupied by Volkare starts Volkare combat with 0 rep loss,
    // is_at_fortified_site == true, leaves Keep garrison untouched and Keep unconquered.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        let target = HexCoord::new(1, 0);
        let mut keep_hex = make_hex(target, Terrain::Plains, Some(make_site(SiteType::Keep, false)));
        keep_hex
            .enemies
            .push(hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false));
        state.map.hexes.insert(target.key(), keep_hex);

        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;
        state.players[0].reputation = 1;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });

        let combat = state.combat.as_ref().expect("Volkare combat");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        assert!(combat.is_at_fortified_site);
        assert_eq!(
            state.players[0].reputation, 1,
            "Volkare on unconquered Keep must incur 0 Reputation penalty"
        );
        assert_eq!(
            combat.enemies.len(),
            2,
            "Keep garrison must not join Volkare combat"
        );
        assert!(
            !state.map.hexes[&target.key()].enemies[0].is_revealed,
            "Keep garrison must stay face-down when assaulting Volkare"
        );

        let troop_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        state.players[0].combat_accumulator.attack.siege = 5;
        state.players[0].combat_accumulator.attack.siege_elements.physical = 5;
        kill_enemy_in_current_phase(&mut state, &mut undo, &troop_id);
        skip_remaining_combat_phases(&mut state, &mut undo);

        let keep = state.map.hexes[&target.key()].site.as_ref().unwrap();
        assert!(!keep.is_conquered, "defeating Volkare must leave Keep unconquered");
        assert_eq!(keep.owner, None);
        assert!(state.map.hexes[&target.key()].shield_tokens.is_empty());
        assert_eq!(state.map.hexes[&target.key()].enemies.len(), 1);
        assert_eq!(
            state.players[0].position,
            Some(target),
            "defeating Volkare keeps player on target immediately after combat"
        );

        // If play continues past Volkare's defeat to EndTurn, the unconquered Keep is still
        // garrisoned/unsafe, so standard Forced Withdrawal withdraws off the unconquered Keep.
        apply(&mut state, &mut undo, LegalAction::EndTurn);
        assert_eq!(state.players[0].position, Some(HexCoord::new(0, 0)));
        assert_eq!(count_all_wounds(&state, 0), 1);
    }

    // Part B: Rival-owned Keep occupied by opponent AND empty gray token pile must NOT
    // block assaulting Volkare there (`evaluate_move_entry` bypass).
    {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        let origin = HexCoord::new(0, 0);
        let target = HexCoord::new(1, 0);
        state.map.hexes.clear();
        state
            .map
            .hexes
            .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
        let mut rival_keep = make_site(SiteType::Keep, true);
        rival_keep.owner = Some(state.players[1].id.clone());
        state
            .map
            .hexes
            .insert(target.key(), make_hex(target, Terrain::Plains, Some(rival_keep)));

        // Rival stands on their own Keep AND gray token supply is completely empty.
        state.players[0].position = Some(origin);
        state.players[1].position = Some(target);
        state.enemy_tokens.gray_draw.clear();
        state.enemy_tokens.gray_discard.clear();
        state.players[0].move_points = 4;

        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );

        let mut undo = UndoStack::new();
        assert_eq!(
            move_cost_for(&state, &undo, target),
            Some(2),
            "opponent presence and empty gray pile on rival Keep must not block Volkare assault"
        );
        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        let combat = state.combat.as_ref().expect("Volkare combat");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        assert!(combat.is_at_fortified_site);
        assert_eq!(state.players[0].reputation, 0);
    }

    // Part C: Unconquered City occupied by Volkare does not draw city defenders or charge rep.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        let target = HexCoord::new(1, 0);
        state.scenario_config.cities_can_be_entered = false;
        state.map.hexes.insert(
            target.key(),
            make_hex(target, Terrain::Plains, Some(make_site(SiteType::City, false))),
        );
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        let combat = state.combat.as_ref().expect("Volkare combat");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        assert!(combat.is_at_fortified_site);
        assert_eq!(state.players[0].reputation, 0);
        assert!(
            state.map.hexes[&target.key()].enemies.is_empty(),
            "City defenders must not be drawn when assaulting Volkare on a City"
        );
    }

    // Part D: Destroyed City (Lost Relic) occupied by Volkare AND another Hero with empty
    // hex.enemies bypasses destroyed-city PvPOccupied / NoGarrisonTokens blocks and treats
    // Volkare's troops as unfortified (is_at_fortified_site == false, Ranged allowed).
    {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;
        state.scenario_config.destroyed_cities = true;

        let origin = HexCoord::new(0, 0);
        let target = HexCoord::new(1, 0);
        state.map.hexes.clear();
        state
            .map
            .hexes
            .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
        state.map.hexes.insert(
            target.key(),
            make_hex(target, Terrain::Lake, Some(make_site(SiteType::City, false))),
        );
        state.players[0].position = Some(origin);
        state.players[1].position = Some(target);
        state.players[0].move_points = 4;

        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );

        let mut undo = UndoStack::new();
        assert_eq!(
            move_cost_for(&state, &undo, target),
            Some(2),
            "Volkare on destroyed city must bypass destroyed-city PvPOccupied and NoGarrisonTokens"
        );
        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });

        let combat = state.combat.as_ref().expect("Volkare combat on destroyed city");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        assert!(
            !combat.is_at_fortified_site,
            "destroyed city must not grant site fortification to Volkare"
        );
        let prowler_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_PROWLERS)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &prowler_id),
            "Ranged attack must work against non-Fortified troop on destroyed city"
        );
    }
}

// =============================================================================
// 8. Edge Case #3: Co-located Hero on assault_origin & Space Bending Over Wall
// =============================================================================

#[test]
fn volkare_assault_from_colocated_hero_and_space_bending_over_wall() {
    // Part A: Attacking Volkare from a non-Portal, non-conquered-City hex occupied by another
    // Hero makes assault_origin unsafe at EndTurn, triggering Forced Withdrawal (1 Wound).
    {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        let start = HexCoord::new(0, 0);
        let hero_hex = HexCoord::new(1, 0);
        let volkare_hex = HexCoord::new(2, 0);
        state.map.hexes.clear();
        for coord in [start, hero_hex, volkare_hex] {
            state
                .map
                .hexes
                .insert(coord.key(), make_hex(coord, Terrain::Plains, None));
        }

        state.players[0].position = Some(start);
        state.players[1].position = Some(hero_hex);
        state.players[0].move_points = 6;
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        place_volkare(
            &mut state,
            volkare_hex,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );

        let mut undo = UndoStack::new();
        apply(&mut state, &mut undo, LegalAction::Move { target: hero_hex, cost: 2 });
        apply(
            &mut state,
            &mut undo,
            LegalAction::Move {
                target: volkare_hex,
                cost: 2,
            },
        );
        skip_remaining_combat_phases(&mut state, &mut undo);

        // Free withdrawal returns to hero_hex first.
        assert_eq!(state.players[0].position, Some(hero_hex));
        assert!(!is_safe_space(&state, 0, hero_hex));

        // Play card sideways or end turn (HAS_COMBATTED_THIS_TURN already satisfies min turn).
        let wounds_before_end_turn = count_all_wounds(&state, 0);
        apply(&mut state, &mut undo, LegalAction::EndTurn);

        assert_eq!(
            state.players[0].position,
            Some(start),
            "co-located Hero on non-Portal/non-City assault_origin must trigger Forced Withdrawal"
        );
        assert_eq!(
            count_all_wounds(&state, 0),
            wounds_before_end_turn + 1,
            "backtracking 1 step off co-located Hero hex must add 1 Wound"
        );
        assert_eq!(state.players[1].position, Some(hero_hex));
    }

    // Part B: Space Bending from distance >= 2 over a wall adjacent to Volkare sets
    // is_wall_fortified == false (did not cross the adjacent wall edge) and 0 wall cost.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let origin = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let volkare_hex = HexCoord::new(2, 0);

        // Place walls on EVERY adjacent edge around Volkare's hex (including mid <-> volkare_hex).
        for neighbor in volkare_hex.neighbors() {
            state.map.walls.insert(HexEdge::new(neighbor, volkare_hex));
        }
        assert!(origin.distance(volkare_hex) == 2);
        let _ = mid;

        place_volkare(
            &mut state,
            volkare_hex,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].position = Some(origin);
        state.players[0].hand = vec![
            CardId::from(CARD_SPACE_BENDING),
            CardId::from(CARD_MARCH),
        ];
        give_mana(&mut state, ManaColor::Blue);
        state.players[0].move_points = 4;

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_SPACE_BENDING),
            },
        );
        // Play a card sideways as Move just to make sure Space Bending + standard Move works cleanly.
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
                sideways_as: SidewaysAs::Move,
            },
        );

        assert_eq!(move_cost_for(&state, &undo, volkare_hex), Some(2));
        apply(
            &mut state,
            &mut undo,
            LegalAction::Move {
                target: volkare_hex,
                cost: 2,
            },
        );

        let combat = state.combat.as_ref().expect("Volkare combat via Space Bending");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        assert_eq!(combat.assault_origin, Some(origin));
        assert!(
            !combat.is_wall_fortified,
            "Space Bending jump from distance >= 2 must set is_wall_fortified == false"
        );
        let prowler_id = combat
            .enemies
            .iter()
            .find(|e| e.enemy_id.as_str() == ENEMY_PROWLERS)
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &prowler_id),
            "Space Bending from distance >= 2 leaves Volkare's non-Fortified troop unfortified"
        );
    }
}

// =============================================================================
// 9. Regression: TerrainProhibition (Mist Form / Underground Attack) on Safe Terrain
// =============================================================================

#[test]
fn forced_withdrawal_ignores_terrain_prohibition_on_hills_and_swamp() {
    // Part A: Plains -> Swamp -> play Underground Attack (TerrainProhibition([Swamp, Lake])) ->
    // assault Volkare -> fail -> free return to Swamp -> EndTurn stays on Swamp with 0 FW wounds.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let swamp = HexCoord::new(1, 0);
        let volkare_hex = HexCoord::new(2, 0);
        state
            .map
            .hexes
            .insert(swamp.key(), make_hex(swamp, Terrain::Swamp, None));
        place_volkare(
            &mut state,
            volkare_hex,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );

        state.players[0].hand = vec![CardId::from(CARD_UNDERGROUND_TRAVEL)];
        state.players[0].move_points = 5;
        give_mana(&mut state, ManaColor::Green);
        give_mana(&mut state, ManaColor::Black);
        state.time_of_day = mk_types::enums::TimeOfDay::Night;

        apply(&mut state, &mut undo, LegalAction::Move { target: swamp, cost: 5 });
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_UNDERGROUND_TRAVEL),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        apply(
            &mut state,
            &mut undo,
            LegalAction::Move {
                target: volkare_hex,
                cost: 1,
            },
        );
        skip_remaining_combat_phases(&mut state, &mut undo);
        assert_eq!(state.players[0].position, Some(swamp));

        let wounds_before = count_all_wounds(&state, 0);
        apply(&mut state, &mut undo, LegalAction::EndTurn);
        assert_eq!(
            state.players[0].position,
            Some(swamp),
            "Underground Attack TerrainProhibition([Swamp, Lake]) must not force withdrawal off safe Swamp"
        );
        assert_eq!(count_all_wounds(&state, 0), wounds_before);
    }

    // Part B: Plains -> Hills -> play Mist Form basic (TerrainProhibition([Hills, Mountain])) ->
    // EndTurn stays on safe Hills with 0 FW wounds.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let hills = HexCoord::new(1, 0);
        state
            .map
            .hexes
            .insert(hills.key(), make_hex(hills, Terrain::Hills, None));
        state.players[0].hand = vec![CardId::from(CARD_MIST_FORM)];
        state.players[0].move_points = 3;
        give_mana(&mut state, ManaColor::Blue);

        apply(&mut state, &mut undo, LegalAction::Move { target: hills, cost: 3 });
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MIST_FORM),
            },
        );
        apply(&mut state, &mut undo, LegalAction::EndTurn);

        assert_eq!(
            state.players[0].position,
            Some(hills),
            "Mist Form TerrainProhibition([Hills, Mountain]) must not force withdrawal off safe Hills"
        );
        assert_eq!(count_all_wounds(&state, 0), 0);
    }
}

// =============================================================================
// 10. Regression: ForfeitTurn Runs Forced Withdrawal When Hand & Deck Empty
// =============================================================================

#[test]
fn forced_withdrawal_runs_on_forfeit_turn_when_hand_and_deck_empty() {
    let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
    let plains = HexCoord::new(0, 0);
    let mtn = HexCoord::new(1, 0);
    let volkare_hex = HexCoord::new(2, 0);
    state
        .map
        .hexes
        .insert(mtn.key(), make_hex(mtn, Terrain::Mountain, None));
    place_volkare(
        &mut state,
        volkare_hex,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
    );

    // Empty deck and 2-card hand so playing Underground Attack + March leaves hand & deck empty.
    state.players[0].deck.clear();
    state.players[0].hand = vec![
        CardId::from(CARD_UNDERGROUND_TRAVEL),
        CardId::from(CARD_MARCH),
    ];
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
    apply(&mut state, &mut undo, LegalAction::Move { target: mtn, cost: 1 });
    apply(
        &mut state,
        &mut undo,
        LegalAction::Move {
            target: volkare_hex,
            cost: 1,
        },
    );

    // Advance to Block, spend the final card sideways, and block all attacks so 0 combat wounds land.
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    apply(
        &mut state,
        &mut undo,
        LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Block,
        },
    );
    let block_targets: Vec<(mk_types::ids::CombatInstanceId, usize)> = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .map(|e| (e.instance_id.clone(), 0usize))
        .collect();
    for (enemy_instance_id, attack_index) in block_targets {
        state.players[0].combat_accumulator.block = 30;
        state.players[0].combat_accumulator.block_elements.cold_fire = 30;
        apply(
            &mut state,
            &mut undo,
            LegalAction::DeclareBlock {
                enemy_instance_id,
                attack_index,
            },
        );
    }
    skip_remaining_combat_phases(&mut state, &mut undo);

    // Returned freely to Mountain with empty hand + empty deck after playing cards & fighting:
    // EndTurn is offered (not forced ForfeitTurn). Verify EndTurn runs Forced Withdrawal, and
    // verify direct ForfeitTurn also preserves Forced Withdrawal as a safety net.
    assert_eq!(state.players[0].position, Some(mtn));
    assert!(state.players[0].hand.is_empty());
    assert!(state.players[0].deck.is_empty());
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::EndTurn));
    assert!(!legal.actions.contains(&LegalAction::ForfeitTurn));

    {
        let mut end_turn_state = state.clone();
        let mut end_turn_undo = UndoStack::new();
        apply(&mut end_turn_state, &mut end_turn_undo, LegalAction::EndTurn);
        assert_eq!(end_turn_state.players[0].position, Some(plains));
        assert_eq!(count_all_wounds(&end_turn_state, 0), 1);
    }

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, epoch).unwrap();

    assert_eq!(
        state.players[0].position,
        Some(plains),
        "ForfeitTurn must still run Forced Withdrawal off unsafe Mountain"
    );
    assert_eq!(
        count_all_wounds(&state, 0),
        1,
        "ForfeitTurn Forced Withdrawal must add 1 Wound per step backtracked"
    );
    assert!(
        state.players[0].play_area.is_empty(),
        "ForfeitTurn must flush play_area into discard"
    );
    assert!(state.players[0].turn_move_history.is_empty());

    // Part B: ForfeitTurn with active Banner of Protection pauses on BannerProtectionChoice
    // so Forced Withdrawal wounds can be removed, then resumes forfeit's no-draw cleanup.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let plains = HexCoord::new(0, 0);
        let mtn = HexCoord::new(1, 0);
        state
            .map
            .hexes
            .insert(mtn.key(), make_hex(mtn, Terrain::Mountain, None));
        state.players[0].deck.clear();
        state.players[0].hand = vec![
            CardId::from(CARD_UNDERGROUND_TRAVEL),
            CardId::from(CARD_MARCH),
        ];
        state.players[0]
            .removed_cards
            .push(CardId::from(CARD_BANNER_OF_PROTECTION));
        state.players[0]
            .flags
            .insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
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
        apply(&mut state, &mut undo, LegalAction::Move { target: mtn, cost: 1 });
        // Spend the final card in hand while standing on unsafe Mountain; verify direct
        // ForfeitTurn still triggers BannerProtectionChoice for Forced Withdrawal wounds.
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
        );
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, epoch).unwrap();

        assert_eq!(state.players[0].position, Some(plains));
        assert_eq!(count_all_wounds(&state, 0), 1);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.contains(&LegalAction::ResolveBannerProtection { remove_all: true }),
            "ForfeitTurn must offer BannerProtectionChoice for Forced Withdrawal wounds"
        );

        apply(
            &mut state,
            &mut undo,
            LegalAction::ResolveBannerProtection { remove_all: true },
        );
        assert_eq!(
            count_all_wounds(&state, 0),
            0,
            "Banner of Protection must remove Forced Withdrawal wound during ForfeitTurn"
        );
        assert!(
            state.players[0]
                .removed_cards
                .contains(&CardId::from(CARD_BANNER_OF_PROTECTION)),
            "Banner of Protection must be destroyed when used during ForfeitTurn"
        );
        assert!(state.players[0].play_area.is_empty());
        assert!(state.players[0].turn_move_history.is_empty());
        // Mid-turn ForfeitTurn does not auto-announce EoR; start-of-turn ForfeitTurn announces EoR
        // and finishes the solo round cleanly with empty hand.
        assert_eq!(state.round, 1);
        assert!(state.end_of_round_announced_by.is_none());
        apply(&mut state, &mut undo, LegalAction::ForfeitTurn);
        assert_eq!(state.round, 2, "solo round must finish on start-of-turn ForfeitTurn after Banner removes the last wound");
    }
}

// =============================================================================
// 11. Regression: Fixed-Cost Overlay Safety & UndergroundTravel Skips Unsafe Hexes
// =============================================================================

#[test]
fn forced_withdrawal_honors_fixed_cost_overlays_and_underground_travel_skips_volkare() {
    // Part A: HiddenValley overlay placed over Lake is safe at EndTurn (0 FW wounds,
    // and Hidden Valley's end-of-turn wound removal triggers normally).
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let overlay_hex = HexCoord::new(1, 0);
        state
            .map
            .hexes
            .insert(overlay_hex.key(), make_hex(overlay_hex, Terrain::Lake, None));
        place_overlay_tile(&mut state, OverlayTileType::HiddenValley, overlay_hex).unwrap();
        assert!(is_safe_space(&state, 0, overlay_hex));

        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
        state.players[0].move_points = 2;
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
        );
        apply(
            &mut state,
            &mut undo,
            LegalAction::Move {
                target: overlay_hex,
                cost: 2,
            },
        );
        apply(&mut state, &mut undo, LegalAction::EndTurn);

        // Hero stays on HiddenValley overlay (not withdrawn off Lake) and HiddenValley
        // automatically throws away the Wound from hand instead of adding a Forced Withdrawal wound.
        assert_eq!(state.players[0].position, Some(overlay_hex));
        assert_eq!(
            count_all_wounds(&state, 0),
            0,
            "HiddenValley end-of-turn wound removal must remove the Wound instead of Forced Withdrawal"
        );
    }

    // Part B: UndergroundTravel skips destinations occupied by active Volkare, another Hero,
    // or blocked by an active TerrainProhibition (e.g. Mist Form prohibiting Hills).
    {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;
        state.scenario_config.underground_travel_enabled = true;

        let origin = HexCoord::new(0, 0);
        let bridge = HexCoord::new(1, 0);
        let volkare_tomb = HexCoord::new(2, 0);
        let hero_dungeon = HexCoord::new(0, 1);
        let prohibited_hills_tomb = HexCoord::new(0, -1);
        let safe_tomb = HexCoord::new(-1, 0);
        state.map.hexes.clear();
        state.map.hexes.insert(
            origin.key(),
            make_hex(origin, Terrain::Plains, Some(make_site(SiteType::Dungeon, true))),
        );
        state
            .map
            .hexes
            .insert(bridge.key(), make_hex(bridge, Terrain::Plains, None));
        state.map.hexes.insert(
            volkare_tomb.key(),
            make_hex(volkare_tomb, Terrain::Plains, Some(make_site(SiteType::Tomb, true))),
        );
        state.map.hexes.insert(
            hero_dungeon.key(),
            make_hex(hero_dungeon, Terrain::Plains, Some(make_site(SiteType::Dungeon, true))),
        );
        state.map.hexes.insert(
            prohibited_hills_tomb.key(),
            make_hex(
                prohibited_hills_tomb,
                Terrain::Hills,
                Some(make_site(SiteType::Tomb, true)),
            ),
        );
        state.map.hexes.insert(
            safe_tomb.key(),
            make_hex(safe_tomb, Terrain::Plains, Some(make_site(SiteType::Tomb, true))),
        );

        place_volkare(
            &mut state,
            volkare_tomb,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].position = Some(origin);
        state.players[1].position = Some(hero_dungeon);
        state.players[0].hand = vec![CardId::from(CARD_MIST_FORM)];
        state.source.dice.clear();
        give_mana(&mut state, ManaColor::Blue);
        state.players[0].move_points = 5;

        let mut undo = UndoStack::new();
        // Play Mist Form basic -> TerrainProhibition([Hills, Mountain]).
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MIST_FORM),
            },
        );
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::UndergroundTravel { target, .. } if *target == volkare_tomb
            )),
            "UndergroundTravel must not land on active Volkare"
        );
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::UndergroundTravel { target, .. } if *target == hero_dungeon
            )),
            "UndergroundTravel must not land on a conquered Dungeon occupied by another Hero"
        );
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::UndergroundTravel { target, .. } if *target == prohibited_hills_tomb
            )),
            "UndergroundTravel must not land on terrain prohibited by Mist Form"
        );
        assert!(
            legal.actions.contains(&LegalAction::UndergroundTravel {
                target: safe_tomb,
                cost: 2
            }),
            "safe conquered Tomb must remain reachable via UndergroundTravel"
        );
    }
}

// =============================================================================
// 12. Regression: Empty-Trail Guard, Flight History, and Flight Prohibition
// =============================================================================

#[test]
fn forced_withdrawal_empty_history_guard_and_flight_history_and_prohibition() {
    // Part A: Empty turn_move_history on an unsafe non-ally hex leaves position & wounds unchanged
    // (deliberate synthetic/no-move-history safety guard; no BFS teleport).
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
        let mtn = HexCoord::new(1, 0);
        state
            .map
            .hexes
            .insert(mtn.key(), make_hex(mtn, Terrain::Mountain, None));
        state.players[0].position = Some(mtn);
        assert!(state.players[0].turn_move_history.is_empty());

        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
        );
        apply(&mut state, &mut undo, LegalAction::EndTurn);

        assert_eq!(
            state.players[0].position,
            Some(mtn),
            "empty turn_move_history on non-ally unsafe hex must not BFS-teleport"
        );
        assert_eq!(count_all_wounds(&state, 0), 0);
    }

    // Part B: Flight enforces TerrainProhibition independently of hero occupancy across BOTH
    // distance-1 and distance-2 branches (no co-located Hero masking the prohibition check).
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Goldyx);
        let origin = HexCoord::new(0, 0);
        let d1_plains = HexCoord::new(1, 0);
        let d1_hills = HexCoord::new(0, 1);
        let d2_hills = HexCoord::new(2, 0);
        let d2_plains = HexCoord::new(1, 1);

        state.map.hexes.clear();
        state
            .map
            .hexes
            .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
        state
            .map
            .hexes
            .insert(d1_plains.key(), make_hex(d1_plains, Terrain::Plains, None));
        state
            .map
            .hexes
            .insert(d1_hills.key(), make_hex(d1_hills, Terrain::Hills, None));
        state
            .map
            .hexes
            .insert(d2_hills.key(), make_hex(d2_hills, Terrain::Hills, None));
        state
            .map
            .hexes
            .insert(d2_plains.key(), make_hex(d2_plains, Terrain::Plains, None));

        state.players[0].skills = vec![SkillId::from(SKILL_GOLDYX_FLIGHT)];
        state.players[0].hand = vec![CardId::from(CARD_MIST_FORM)];
        state.players[0].move_points = 4;
        give_mana(&mut state, ManaColor::Blue);

        // Mist Form basic adds TerrainProhibition([Hills, Mountain]); Hills are otherwise safe!
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MIST_FORM),
            },
        );
        assert!(is_safe_space(&state, 0, d1_hills));
        assert!(is_safe_space(&state, 0, d2_hills));

        apply(
            &mut state,
            &mut undo,
            LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_GOLDYX_FLIGHT),
            },
        );

        let options = match state.players[0].pending.active.as_ref() {
            Some(mk_types::pending::ActivePending::Choice(choice)) => match &choice.resolution {
                mk_types::pending::ChoiceResolution::FlightDestination { options } => {
                    options.clone()
                }
                other => panic!("expected FlightDestination, got {other:?}"),
            },
            other => panic!("expected Flight choice, got {other:?}"),
        };
        let coords: Vec<HexCoord> = options.iter().map(|o| o.coord).collect();
        assert!(!coords.contains(&d1_hills), "distance-1 prohibited Hills must be excluded");
        assert!(!coords.contains(&d2_hills), "distance-2 prohibited Hills must be excluded");
        assert!(coords.contains(&d1_plains), "distance-1 unprohibited Plains must be allowed");
        assert!(coords.contains(&d2_plains), "distance-2 unprohibited Plains must be allowed");
    }

    // Part C: Flight records its step into turn_move_history so a subsequent move onto an unsafe
    // hex backtracks to the Flight destination (1 Wound, not 2 back to turn start).
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Goldyx);
        let origin = HexCoord::new(0, 0);
        let flight_dest = HexCoord::new(1, 0);
        let mtn = HexCoord::new(2, 0);

        state.map.hexes.clear();
        state
            .map
            .hexes
            .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
        state
            .map
            .hexes
            .insert(flight_dest.key(), make_hex(flight_dest, Terrain::Plains, None));
        state
            .map
            .hexes
            .insert(mtn.key(), make_hex(mtn, Terrain::Mountain, None));

        state.players[0].skills = vec![SkillId::from(SKILL_GOLDYX_FLIGHT)];
        state.players[0].hand = vec![CardId::from(CARD_UNDERGROUND_TRAVEL)];
        give_mana(&mut state, ManaColor::Green);
        give_mana(&mut state, ManaColor::Black);
        state.time_of_day = mk_types::enums::TimeOfDay::Night;

        // Only flight_dest is a safe neighbor, so Flight auto-resolves there.
        apply(
            &mut state,
            &mut undo,
            LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_GOLDYX_FLIGHT),
            },
        );
        assert_eq!(state.players[0].position, Some(flight_dest));
        assert_eq!(
            state.players[0].turn_move_history,
            vec![origin, flight_dest],
            "Flight must record step into turn_move_history"
        );

        // Move onto unsafe Mountain via Underground Attack, then EndTurn.
        apply(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_UNDERGROUND_TRAVEL),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        apply(&mut state, &mut undo, LegalAction::Move { target: mtn, cost: 1 });
        assert_eq!(state.players[0].turn_move_history, vec![origin, flight_dest, mtn]);

        apply(&mut state, &mut undo, LegalAction::EndTurn);
        assert_eq!(
            state.players[0].position,
            Some(flight_dest),
            "Forced Withdrawal must stop at the recorded Flight destination"
        );
        assert_eq!(count_all_wounds(&state, 0), 1);
    }
}

// =============================================================================
// 13. Regression: Cooperative Ally-Hex BFS Traverses Fixed-Cost Sites & Walls
// =============================================================================

#[test]
fn ally_hex_bfs_fallback_traverses_fixed_cost_site_and_respects_walls() {
    // Part A: Ally-shared hex surrounded by impassable Lake except a HiddenValley-on-Lake
    // bridge (occupied by a rampaging orc so traversable but unsafe) leading to safe Plains.
    {
        let mut state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            full_cooperation_2p(),
            SCENARIO_FULL_COOPERATION_2P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        let start = HexCoord::new(0, 0);
        let bridge = HexCoord::new(1, 0);
        let safe_dest = HexCoord::new(2, 0);
        state.map.hexes.clear();
        state.map.walls.clear();
        state
            .map
            .hexes
            .insert(start.key(), make_hex(start, Terrain::Plains, None));
        state
            .map
            .hexes
            .insert(bridge.key(), make_hex(bridge, Terrain::Lake, None));
        state
            .map
            .hexes
            .insert(safe_dest.key(), make_hex(safe_dest, Terrain::Plains, None));
        // Place HiddenValley fixed-cost overlay over Lake, then add a rampaging enemy so `bridge`
        // is unsafe as a destination yet traversable by BFS via `has_fixed_cost_site`.
        place_overlay_tile(&mut state, OverlayTileType::HiddenValley, bridge).unwrap();
        place_rampaging_orc(&mut state, bridge, ENEMY_PROWLERS, 1);

        state.players[0].position = Some(start);
        state.players[1].position = Some(start);
        state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let mut undo = UndoStack::new();
        apply(&mut state, &mut undo, LegalAction::EndTurn);

        assert_eq!(
            state.players[0].position,
            Some(safe_dest),
            "ally-hex BFS fallback must traverse fixed-cost overlay over Lake to reach safe Plains"
        );
        assert_eq!(count_all_wounds(&state, 0), 2);
    }

    // Part B: Wall edge rejected before marking `next` visited so an alternate open route
    // (`S -> Y -> X`) still finds `X` even though `X` is first encountered across a wall from `S`.
    {
        let mut state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            full_cooperation_2p(),
            SCENARIO_FULL_COOPERATION_2P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        let s = HexCoord::new(0, 0);
        let x = HexCoord::new(1, -1); // NE of S (checked first in HexDirection::ALL)
        let y = HexCoord::new(0, -1); // NW of S (checked later, adjacent to both S and X)
        state.map.hexes.clear();
        state.map.walls.clear();
        state
            .map
            .hexes
            .insert(s.key(), make_hex(s, Terrain::Plains, None));
        state
            .map
            .hexes
            .insert(x.key(), make_hex(x, Terrain::Plains, None));
        state
            .map
            .hexes
            .insert(y.key(), make_hex(y, Terrain::Plains, None));
        // Wall between S and X; open edges S-Y and Y-X; rampager on Y makes Y traversable but unsafe.
        state.map.walls.insert(HexEdge::new(s, x));
        place_rampaging_orc(&mut state, y, ENEMY_PROWLERS, 1);

        state.players[0].position = Some(s);
        state.players[1].position = Some(s);
        state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let mut undo = UndoStack::new();
        apply(&mut state, &mut undo, LegalAction::EndTurn);

        assert_eq!(
            state.players[0].position,
            Some(x),
            "ally-hex BFS must reach X via open path S->Y->X without wall edge poisoning visited"
        );
        assert_eq!(count_all_wounds(&state, 0), 2);
    }
}

// =============================================================================
// 14. Optional Adjacent Rampaging Challenges on Volkare Assault (#1574)
// =============================================================================

#[test]
fn volkare_assault_optional_challenge_defers_reveal_and_rng_until_confirmed_or_undone() {
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let opt_a = HexCoord::new(2, 0);
    let opt_b = HexCoord::new(2, -1);

    // Part A: Undo before reveal reverses the move cleanly; Volkare tokens & RNG untouched.
    // Confirming without adding reveals Volkare's army, rolls his mana die, and sets a checkpoint.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Norowas);
        place_rampaging_orc(&mut state, opt_a, ENEMY_PROWLERS, 2);
        place_rampaging_orc(&mut state, opt_b, ENEMY_DIGGERS, 1);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        let rng_before = state.rng;
        let die_before = state.volkare.as_ref().unwrap().mana_die;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });

        assert!(state.combat.is_none());
        assert_eq!(state.players[0].position, Some(target));
        assert_eq!(state.players[0].move_points, 0);
        assert!(matches!(
            &state.players[0].pending.active,
            Some(ActivePending::ChallengeRampagingSelection(p))
                if p.selected_hexes.is_empty()
                    && p.available_hexes == vec![opt_b, opt_a]
                    && p.origin == RampagingChallengeOrigin::VolkareAssault {
                        assault_origin: origin,
                        target,
                    }
        ));
        assert!(
            !state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed,
            "Volkare's army tokens must stay face-down while choosing optional challenges"
        );
        assert_eq!(
            state.rng, rng_before,
            "Volkare's mana die must not roll while choosing optional challenges"
        );
        assert_eq!(state.volkare.as_ref().unwrap().mana_die, die_before);
        assert!(undo.can_undo(), "move onto Volkare with optional rampagers remains undoable");

        // Adding a non-final optional hex keeps Volkare unrevealed and undoable.
        apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: opt_a });
        assert!(state.combat.is_none());
        assert!(
            !state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed
        );
        assert_eq!(state.rng, rng_before);
        assert!(undo.can_undo());

        // Undo reverses AddRampagingHex, then Undo reverses the Move itself back to origin.
        apply(&mut state, &mut undo, LegalAction::Undo);
        assert!(matches!(
            &state.players[0].pending.active,
            Some(ActivePending::ChallengeRampagingSelection(p))
                if p.selected_hexes.is_empty() && p.available_hexes == vec![opt_b, opt_a]
        ));
        apply(&mut state, &mut undo, LegalAction::Undo);
        assert_eq!(state.players[0].position, Some(origin));
        assert_eq!(state.players[0].move_points, 4);
        assert!(state.players[0].pending.active.is_none());
        assert!(
            !state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed
        );
        assert_eq!(state.rng, rng_before);

        // Re-enter and confirm without adding either optional marauder.
        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        apply(&mut state, &mut undo, LegalAction::ConfirmRampagingChallenge);

        let combat = state.combat.as_ref().expect("combat starts on confirm");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        assert_eq!(combat.assault_origin, Some(origin));
        assert_eq!(combat.combat_hex_coord, Some(target));
        assert_eq!(combat.enemies.len(), 2, "only Volkare troop + Volkare personal");
        assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed);
        assert_ne!(state.rng, rng_before, "confirming must roll Volkare's mana die via RNG");
        assert!(
            !undo.can_undo(),
            "confirming Volkare assault must set an irreversible undo checkpoint"
        );
    }

    // Part B: Adding the final optional hex auto-confirms, reveals army, rolls die, checkpoints.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Norowas);
        place_rampaging_orc(&mut state, opt_a, ENEMY_PROWLERS, 2);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        let rng_before = state.rng;
        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        assert!(undo.can_undo());
        assert_eq!(state.rng, rng_before);

        apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: opt_a });
        let combat = state.combat.as_ref().expect("final AddRampagingHex auto-confirms combat");
        assert_eq!(combat.combat_context, CombatContext::Volkare);
        assert_eq!(combat.enemies.len(), 3, "Volkare troop + challenged marauder + Volkare personal");
        assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed);
        assert_ne!(state.rng, rng_before, "auto-confirm must roll Volkare's mana die via RNG");
        assert!(
            !undo.can_undo(),
            "auto-confirming Volkare assault must set an irreversible undo checkpoint"
        );
    }
}

#[test]
fn volkare_assault_walled_optional_challenge_isolates_wall_fortification() {
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let provoked_open = HexCoord::new(1, -1); // common neighbor of origin and target (unwalled)
    let challenged_walled = HexCoord::new(2, 0); // adjacent to target only (walled from target)

    // Case A: Open Plains (no wall crossed by Hero), challenge adjacent rampager across a wall.
    // ONLY the challenged rampager is wall-fortified; Volkare's troop stays unfortified.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        state.map.walls.insert(HexEdge::new(target, challenged_walled));
        place_rampaging_orc(&mut state, challenged_walled, ENEMY_PROWLERS, 2);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        apply(
            &mut state,
            &mut undo,
            LegalAction::AddRampagingHex {
                hex: challenged_walled,
            },
        );

        let combat = state.combat.as_ref().expect("Volkare combat started");
        let troop_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        let walled_ramp_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == challenged_walled))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();

        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &troop_id),
            "Volkare's non-Fortified troop must remain Ranged-targetable when Hero crossed no wall"
        );
        assert!(
            !can_target_enemy_with(&state, &undo, CombatType::Ranged, &walled_ramp_id),
            "challenged rampager across wall from Volkare must block Ranged"
        );
        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Siege, &walled_ramp_id),
            "challenged rampager across wall from Volkare must allow Siege"
        );
    }

    // Case B: Hero crosses a wall onto Volkare, provokes an unwalled rampager, AND challenges a
    // walled rampager. Volkare's troop + walled rampager are fortified; unwalled provoked rampager
    // remains unfortified.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        state.map.walls.insert(HexEdge::new(origin, target));
        state.map.walls.insert(HexEdge::new(target, challenged_walled));
        place_rampaging_orc(&mut state, provoked_open, ENEMY_PROWLERS, 2);
        place_rampaging_orc(&mut state, challenged_walled, ENEMY_PROWLERS, 3);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 3 });
        assert!(matches!(
            &state.players[0].pending.active,
            Some(ActivePending::ChallengeRampagingSelection(p))
                if p.selected_hexes == vec![provoked_open]
                    && p.available_hexes == vec![challenged_walled]
                    && p.origin == RampagingChallengeOrigin::VolkareAssault {
                        assault_origin: origin,
                        target,
                    }
        ));
        apply(
            &mut state,
            &mut undo,
            LegalAction::AddRampagingHex {
                hex: challenged_walled,
            },
        );

        let combat = state.combat.as_ref().expect("Volkare combat started");
        let troop_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        let provoked_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == provoked_open))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        let walled_ramp_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == challenged_walled))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();

        assert!(
            !can_target_enemy_with(&state, &undo, CombatType::Ranged, &troop_id)
                && can_target_enemy_with(&state, &undo, CombatType::Siege, &troop_id),
            "Volkare's troop must be Single-fortified when Hero crossed a wall"
        );
        assert!(
            can_target_enemy_with(&state, &undo, CombatType::Ranged, &provoked_id),
            "unwalled provoked rampager must stay unfortified even when Hero crossed a wall"
        );
        assert!(
            !can_target_enemy_with(&state, &undo, CombatType::Ranged, &walled_ramp_id)
                && can_target_enemy_with(&state, &undo, CombatType::Siege, &walled_ramp_id),
            "walled challenged rampager must be Single-fortified"
        );
    }
}

#[test]
fn volkare_assault_underground_attack_suppresses_wall_fortification_on_challenged_rampager() {
    let (mut state, mut undo) = setup_solo_flat_map(Hero::Arythea);
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let challenged_walled = HexCoord::new(2, 0);

    state.map.walls.insert(HexEdge::new(origin, target));
    state.map.walls.insert(HexEdge::new(target, challenged_walled));
    place_rampaging_orc(&mut state, challenged_walled, ENEMY_PROWLERS, 2);
    place_volkare(
        &mut state,
        target,
        vec![
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false),
            hex_enemy(ENEMY_GUARDSMEN, 1, EnemyColor::Gray, false),
        ],
    );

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
    apply(&mut state, &mut undo, LegalAction::Move { target, cost: 1 });
    apply(
        &mut state,
        &mut undo,
        LegalAction::AddRampagingHex {
            hex: challenged_walled,
        },
    );

    let combat = state.combat.as_ref().expect("Volkare combat started");
    let troop_prowler_id = combat
        .enemies
        .iter()
        .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }) && e.enemy_id.as_str() == ENEMY_PROWLERS)
        .unwrap()
        .instance_id
        .as_str()
        .to_string();
    let troop_guardsmen_id = combat
        .enemies
        .iter()
        .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }) && e.enemy_id.as_str() == ENEMY_GUARDSMEN)
        .unwrap()
        .instance_id
        .as_str()
        .to_string();
    let walled_ramp_id = combat
        .enemies
        .iter()
        .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == challenged_walled))
        .unwrap()
        .instance_id
        .as_str()
        .to_string();

    assert!(
        can_target_enemy_with(&state, &undo, CombatType::Ranged, &troop_prowler_id),
        "Underground Attack must suppress wall fortification on Volkare's unprinted-Fortified troop"
    );
    assert!(
        can_target_enemy_with(&state, &undo, CombatType::Ranged, &walled_ramp_id),
        "Underground Attack must suppress wall fortification on the walled challenged rampager"
    );
    assert!(
        !can_target_enemy_with(&state, &undo, CombatType::Ranged, &troop_guardsmen_id)
            && can_target_enemy_with(&state, &undo, CombatType::Siege, &troop_guardsmen_id),
        "printed Fortified still blocks Ranged and allows Siege under Underground Attack"
    );
}

#[test]
fn volkare_assault_optionally_challenged_rampager_settles_separately() {
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let opt_hex = HexCoord::new(2, 0);

    // Part A: Defeat all VolkareTroops while leaving optionally challenged rampager alive.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        place_rampaging_orc(&mut state, opt_hex, ENEMY_PROWLERS, 2);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: opt_hex });

        let combat = state.combat.as_ref().expect("Volkare + challenged combat");
        let troop_id = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::VolkareTroop { .. }))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();
        let ramp_enemy = combat
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == opt_hex))
            .expect("challenged marauder present as separate MapToken");
        assert!(!ramp_enemy.is_required_for_conquest);

        state.players[0].combat_accumulator.attack.ranged = 5;
        state.players[0].combat_accumulator.attack.ranged_elements.physical = 5;
        kill_enemy_in_current_phase(&mut state, &mut undo, &troop_id);
        skip_remaining_combat_phases(&mut state, &mut undo);

        let volkare = state.volkare.as_ref().unwrap();
        assert!(volkare.is_defeated);
        assert_eq!(volkare.position, None);
        assert_eq!(state.players[0].position, Some(target));
        assert!(state.completed_combat.as_ref().unwrap().victory);
        assert_eq!(state.map.hexes[&opt_hex.key()].enemies.len(), 1);
        assert_eq!(state.players[0].reputation, 0);
    }

    // Part B: Defeat ONLY the optionally challenged rampager while leaving Volkare's troop alive.
    {
        let (mut state, mut undo) = setup_solo_flat_map(Hero::Tovak);
        place_rampaging_orc(&mut state, opt_hex, ENEMY_PROWLERS, 2);
        place_volkare(
            &mut state,
            target,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        );
        state.players[0].move_points = 4;

        apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
        apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: opt_hex });

        let ramp_id = state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .find(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { hex_coord, .. } if hex_coord == opt_hex))
            .unwrap()
            .instance_id
            .as_str()
            .to_string();

        state.players[0].combat_accumulator.attack.ranged = 5;
        state.players[0].combat_accumulator.attack.ranged_elements.physical = 5;
        kill_enemy_in_current_phase(&mut state, &mut undo, &ramp_id);
        skip_remaining_combat_phases(&mut state, &mut undo);

        let volkare = state.volkare.as_ref().unwrap();
        assert!(!volkare.is_defeated);
        assert_eq!(volkare.position, Some(target));
        assert_eq!(volkare.army.as_ref().unwrap().remaining_count(), 1);
        assert_eq!(state.players[0].position, Some(origin));
        assert!(!state.completed_combat.as_ref().unwrap().victory);
        assert!(state.map.hexes[&opt_hex.key()].enemies.is_empty());
        assert!(state.map.hexes[&opt_hex.key()].rampaging_enemies.is_empty());
        assert_eq!(state.players[0].reputation, 1);
    }
}
