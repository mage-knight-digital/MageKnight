//! Volkare entity lifecycle, mana die rolling, and movement primitives (Lost Legion).
//!
//! Volkare is a non-player antagonist stored in `GameState::volkare` rather than
//! `GameState::players` or `DummyPlayer`. When moving, Volkare participates in
//! `turn_order` under `VOLKARE_ACTOR_ID`.

use mk_data::pile_helpers::TokenPileStore;
use mk_types::enums::ManaColor;
use mk_types::hex::HexCoord;
use mk_types::ids::PlayerId;
use mk_types::state::{GameState, VolkareMovementMode, VolkareState};

/// Volkare's actor ID in `turn_order`.
pub use mk_types::state::VOLKARE_ACTOR_ID;

/// Check if an actor ID refers to Volkare.
pub fn is_volkare_actor(id: &str) -> bool {
    id == VOLKARE_ACTOR_ID
}

/// Errors from Volkare step movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolkareMoveError {
    NoVolkare,
    Defeated,
    Static,
    NotOnMap,
    NotAdjacent,
}

/// Result of a successful Volkare step movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolkareMoveResult {
    pub from: HexCoord,
    pub to: HexCoord,
    pub on_map: bool,
}

/// Spawn Volkare onto `state`, rolling his initial mana die via `state.rng`.
///
/// If Volkare already exists with an attached army, any tokens still owned by that army
/// are returned to `state.enemy_tokens` discard piles so no tokens are lost from supply.
/// When `movement_mode == VolkareMovementMode::Moving`, ensures `VOLKARE_ACTOR_ID`
/// is present in `state.turn_order` without duplicating it.
pub fn spawn_volkare(
    state: &mut GameState,
    position: Option<HexCoord>,
    movement_mode: VolkareMovementMode,
) {
    if let Some(old_army) = state.volkare.as_mut().and_then(|v| v.army.take()) {
        for token in old_army.tokens {
            state.enemy_tokens.discard_token(token.color, &token.token_id);
        }
    }
    let mana_die = crate::mana::roll_die_color(&mut state.rng);
    state.volkare = Some(VolkareState {
        position,
        movement_mode,
        mana_die,
        selected_tactic: None,
        round_order_token_flipped: false,
        is_defeated: false,
        army: None,
    });
    if movement_mode == VolkareMovementMode::Moving {
        let volkare_id = PlayerId::from(VOLKARE_ACTOR_ID);
        if !state.turn_order.contains(&volkare_id) {
            state.turn_order.push(volkare_id);
        }
    }
}

/// Place or reposition Volkare's figure (e.g. on tile/camp reveal).
pub fn set_volkare_position(state: &mut GameState, position: Option<HexCoord>) {
    if let Some(ref mut volkare) = state.volkare {
        volkare.position = position;
    }
}

/// Remove Volkare from the map upon defeat.
pub fn remove_volkare_from_map(state: &mut GameState) {
    if let Some(ref mut volkare) = state.volkare {
        volkare.position = None;
        volkare.is_defeated = true;
    }
}

/// Roll Volkare's dedicated 6-sided mana die via `state.rng` and store the result.
pub fn roll_volkare_mana_die(state: &mut GameState) -> Option<ManaColor> {
    let volkare = state.volkare.as_mut()?;
    let color = crate::mana::roll_die_color(&mut state.rng);
    volkare.mana_die = color;
    Some(color)
}

/// Move Volkare 1 adjacent hex with zero cost, ignoring terrain, walls, sites, and rampaging enemies.
///
/// Does not require `target` to exist in `state.map.hexes`; reports `on_map` in the result.
pub fn execute_volkare_move(
    state: &mut GameState,
    target: HexCoord,
) -> Result<VolkareMoveResult, VolkareMoveError> {
    let volkare = state.volkare.as_ref().ok_or(VolkareMoveError::NoVolkare)?;
    if volkare.is_defeated {
        return Err(VolkareMoveError::Defeated);
    }
    if volkare.movement_mode == VolkareMovementMode::Static {
        return Err(VolkareMoveError::Static);
    }
    let from = volkare.position.ok_or(VolkareMoveError::NotOnMap)?;
    if from.distance(target) != 1 {
        return Err(VolkareMoveError::NotAdjacent);
    }
    let on_map = state.map.hexes.contains_key(&target.key());
    if let Some(ref mut v) = state.volkare {
        v.position = Some(target);
    }
    Ok(VolkareMoveResult {
        from,
        to: target,
        on_map,
    })
}

/// Execute Volkare's turn in `turn_order`.
///
/// Returns immediately when absent, static, or defeated; clears `round_order_token_flipped`
/// when slowed (Deed Deck movement and combat AI are deferred to `#494`, `#506`, `#508`, and `#489`).
pub fn execute_volkare_turn(state: &mut GameState) {
    let Some(ref mut volkare) = state.volkare else {
        return;
    };
    if volkare.movement_mode == VolkareMovementMode::Static || volkare.is_defeated {
        return;
    }
    volkare.round_order_token_flipped = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrayvec::ArrayVec;
    use mk_data::cards::CARD_MARCH;
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
    use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_THE_RIGHT_MOMENT};
    use mk_types::enums::{
        BasicManaColor, EnemyColor, Hero, RampagingEnemyType, RoundPhase, SiteType, TacticRemovalMode,
        Terrain, TileId, TimeOfDay,
    };
    use mk_types::hex::HexEdge;
    use mk_types::ids::{CardId, EnemyTokenId, SkillId, TacticId};
    use mk_types::legal_action::LegalAction;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        TerrainOrAll,
    };
    use mk_types::state::{HexEnemy, HexState, Site};

    use crate::action_pipeline::apply_legal_action;
    use crate::legal_actions::enumerate_legal_actions;
    use crate::movement::{evaluate_move_step, execute_move, find_provoked_rampaging_enemies};
    use crate::setup::{create_solo_game, create_two_player_game};
    use crate::undo::UndoStack;

    fn insert_hex(state: &mut GameState, coord: HexCoord, terrain: Terrain, site: Option<Site>) {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain,
                tile_id: TileId::StartingA,
                site,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    fn setup_solo_volkare_game(seed: u32, mode: VolkareMovementMode) -> GameState {
        let mut state = create_solo_game(seed, Hero::Norowas);
        state.dummy_player = None;
        state.dummy_player_tactic = None;
        state.turn_order = vec![state.players[0].id.clone()];
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), mode);
        state
    }

    fn play_first_card_and_end_turn(
        state: &mut GameState,
        undo: &mut UndoStack,
        player_idx: usize,
    ) {
        let card_id = state.players[player_idx].hand[0].clone();
        let epoch = state.action_epoch;
        apply_legal_action(
            state,
            undo,
            player_idx,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id,
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(state, undo, player_idx, &LegalAction::EndTurn, epoch).unwrap();
    }

    #[test]
    fn volkare_moves_across_all_terrains_ignoring_cost() {
        let mut state = setup_solo_volkare_game(7, VolkareMovementMode::Moving);
        state.scenario_config.cities_can_be_entered = false;

        let lake = HexCoord::new(1, 0);
        let mountain = HexCoord::new(1, -1);
        let forest = HexCoord::new(0, -1);
        let city = HexCoord::new(-1, 0);
        let off_map = HexCoord::new(-2, 0);

        insert_hex(&mut state, lake, Terrain::Lake, None);
        insert_hex(&mut state, mountain, Terrain::Mountain, None);
        insert_hex(&mut state, forest, Terrain::Forest, None);
        insert_hex(
            &mut state,
            city,
            Terrain::Plains,
            Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        state.map.hexes.remove(&off_map.key());

        let r1 = execute_volkare_move(&mut state, lake).unwrap();
        assert_eq!(r1, VolkareMoveResult { from: HexCoord::new(0, 0), to: lake, on_map: true });

        let r2 = execute_volkare_move(&mut state, mountain).unwrap();
        assert_eq!(r2, VolkareMoveResult { from: lake, to: mountain, on_map: true });

        let r3 = execute_volkare_move(&mut state, forest).unwrap();
        assert_eq!(r3, VolkareMoveResult { from: mountain, to: forest, on_map: true });

        let r4 = execute_volkare_move(&mut state, city).unwrap();
        assert_eq!(r4, VolkareMoveResult { from: forest, to: city, on_map: true });

        let r5 = execute_volkare_move(&mut state, off_map).unwrap();
        assert_eq!(r5, VolkareMoveResult { from: city, to: off_map, on_map: false });
        assert_eq!(state.volkare.as_ref().unwrap().position, Some(off_map));
    }

    #[test]
    fn volkare_ignores_walls_while_player_pays_wall_cost() {
        let mut state = setup_solo_volkare_game(11, VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));

        let from = HexCoord::new(0, 0);
        let to = HexCoord::new(1, 0);
        let ramp_hex = HexCoord::new(1, -1); // adjacent to both `from` and `to`

        insert_hex(&mut state, from, Terrain::Plains, None);
        insert_hex(&mut state, to, Terrain::Forest, None);
        insert_hex(&mut state, ramp_hex, Terrain::Plains, None);

        {
            let h = state.map.hexes.get_mut(&ramp_hex.key()).unwrap();
            h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            h.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                color: EnemyColor::Green,
                is_revealed: true,
            });
        }

        // Walls between from->to and between to->ramp_hex.
        state.map.walls.insert(HexEdge::new(from, to));
        state.map.walls.insert(HexEdge::new(to, ramp_hex));

        // Apply -2 terrain cost discount (min 1): Forest (3) -> 1, then +1 wall => 2.
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("weather_discount"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: -2,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: state.players[0].id.clone(),
        });

        // Player evaluation and move across the wall pays +1 (unaffected by discount) and does not provoke across wall.
        assert_eq!(evaluate_move_step(&state, 0, from, to).cost, Some(2));
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Rampaging enemy separated from `to` by a wall must not provoke"
        );
        state.players[0].position = Some(from);
        state.players[0].move_points = 2;
        let move_res = execute_move(&mut state, 0, to).unwrap();
        assert_eq!(move_res.cost, 2);
        assert!(move_res.provocation.is_none());
        assert_eq!(state.players[0].move_points, 0);
        assert!(state.combat.is_none());

        // Volkare crosses the exact same wall with zero cost and zero block.
        set_volkare_position(&mut state, Some(from));
        let v_res = execute_volkare_move(&mut state, to).unwrap();
        assert_eq!(v_res, VolkareMoveResult { from, to, on_map: true });
        assert_eq!(state.volkare.as_ref().unwrap().position, Some(to));
    }

    #[test]
    fn volkare_does_not_provoke_rampaging_or_interact_with_sites() {
        let mut state = setup_solo_volkare_game(19, VolkareMovementMode::Moving);
        let start = HexCoord::new(0, 0);
        let adj_step = HexCoord::new(1, 0);
        let ramp_hex = HexCoord::new(1, -1); // common neighbor of start and adj_step
        let keep_hex = HexCoord::new(2, -1);

        insert_hex(&mut state, start, Terrain::Plains, None);
        insert_hex(&mut state, adj_step, Terrain::Plains, None);
        insert_hex(&mut state, ramp_hex, Terrain::Plains, None);
        {
            let h = state.map.hexes.get_mut(&ramp_hex.key()).unwrap();
            h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            h.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                color: EnemyColor::Green,
                is_revealed: false,
            });
        }
        insert_hex(
            &mut state,
            keep_hex,
            Terrain::Hills,
            Some(Site {
                site_type: SiteType::Keep,
                owner: None,
                is_conquered: false,
                is_burned: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        state
            .map
            .hexes
            .get_mut(&keep_hex.key())
            .unwrap()
            .enemies
            .push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
                color: EnemyColor::Gray,
                is_revealed: false,
            });

        let rep_before = state.players[0].reputation;
        set_volkare_position(&mut state, Some(start));

        // Step past rampaging hex, directly onto rampaging hex, and onto unconquered fortified Keep.
        execute_volkare_move(&mut state, adj_step).unwrap();
        execute_volkare_move(&mut state, ramp_hex).unwrap();
        execute_volkare_move(&mut state, keep_hex).unwrap();

        assert!(state.combat.is_none());
        assert_eq!(state.players[0].reputation, rep_before);
        assert!(
            state.map.hexes[&ramp_hex.key()].enemies.iter().all(|e| !e.is_revealed),
            "Rampaging enemy token must remain unrevealed"
        );
        let keep = state.map.hexes.get(&keep_hex.key()).unwrap();
        assert!(!keep.site.as_ref().unwrap().is_conquered);
        assert!(
            keep.enemies.iter().all(|e| !e.is_revealed),
            "Keep garrison must remain unrevealed"
        );
    }

    #[test]
    fn static_volkare_cannot_move_and_does_not_take_turns() {
        let mut state = create_solo_game(33, Hero::Arythea);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Static);

        // Static Volkare is omitted from turn_order and coexists with DummyPlayer.
        assert!(!state.turn_order.iter().any(|id| is_volkare_actor(id.as_str())));
        assert!(state.dummy_player.is_some());
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::Static)
        );
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;
        execute_volkare_turn(&mut state);
        assert!(
            state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Static Volkare must not execute or clear round_order_token_flipped"
        );

        // DummyPlayer turn still executes normally in turn_order alongside static Volkare.
        let dummy_idx_before = state.dummy_player.as_ref().unwrap().current_turn_index;
        let mut next_turn_idx = 1; // points to __dummy__
        crate::end_turn::advance_past_non_player_turns(&mut state, &mut next_turn_idx);
        assert_eq!(next_turn_idx, 0);
        assert_eq!(
            state.dummy_player.as_ref().unwrap().current_turn_index,
            dummy_idx_before + 1
        );

        // Also cover lifecycle error variants on a moving Volkare.
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::NotOnMap)
        );
        set_volkare_position(&mut state, Some(HexCoord::new(0, 0)));
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(2, 0)),
            Err(VolkareMoveError::NotAdjacent)
        );
        remove_volkare_from_map(&mut state);
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::Defeated)
        );
        state.volkare = None;
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::NoVolkare)
        );
    }

    #[test]
    fn volkare_mana_die_rolls_deterministically_with_rng() {
        let mut state_a = create_solo_game(101, Hero::Tovak);
        let mut state_b = create_solo_game(101, Hero::Tovak);

        // When no Volkare is present, roll_volkare_mana_die returns None without advancing RNG.
        let rng_before = state_a.rng;
        assert_eq!(roll_volkare_mana_die(&mut state_a), None);
        assert_eq!(state_a.rng, rng_before);

        spawn_volkare(&mut state_a, None, VolkareMovementMode::Moving);
        spawn_volkare(&mut state_b, None, VolkareMovementMode::Moving);
        assert_eq!(
            state_a.volkare.as_ref().unwrap().mana_die,
            state_b.volkare.as_ref().unwrap().mana_die
        );
        assert_eq!(state_a.rng, state_b.rng);

        for _ in 0..10 {
            let rng_prev = state_a.rng;
            let c_a = roll_volkare_mana_die(&mut state_a).unwrap();
            let c_b = roll_volkare_mana_die(&mut state_b).unwrap();
            assert_eq!(c_a, c_b);
            assert_eq!(state_a.volkare.as_ref().unwrap().mana_die, c_a);
            assert_ne!(state_a.rng, rng_prev);
        }
    }

    #[test]
    fn volkare_participates_in_tactic_selection_and_round_order_integration() {
        let mut state = setup_solo_volkare_game(42, VolkareMovementMode::Moving);
        state.scenario_config.tactic_removal_mode = TacticRemovalMode::AllUsed;
        state.available_tactics = vec![
            TacticId::from(TACTIC_EARLY_BIRD),
            TacticId::from(TACTIC_THE_RIGHT_MOMENT),
        ];
        let mut undo = UndoStack::new();

        assert!(
            !state
                .tactics_selection_order
                .iter()
                .any(|id| is_volkare_actor(id.as_str())),
            "VOLKARE_ACTOR_ID must never enter tactics_selection_order"
        );

        // Human picks TheRightMoment (#6); Volkare deterministically gets EarlyBird (#1).
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_THE_RIGHT_MOMENT),
            },
            epoch,
        )
        .unwrap();

        assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
        assert_eq!(
            state.volkare.as_ref().unwrap().selected_tactic,
            Some(TacticId::from(TACTIC_EARLY_BIRD))
        );
        assert_eq!(
            state.turn_order,
            vec![PlayerId::from(VOLKARE_ACTOR_ID), state.players[0].id.clone()]
        );
        // Volkare acted first automatically, so human is now active.
        assert_eq!(state.current_player_index, 1);

        // Flip Volkare's round-order token (slow-down) and end human's turn to cycle back through Volkare.
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;
        // Keep cards in hand so round doesn't auto-end when playing 1 card.
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert!(
            !state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare's next turn must clear round_order_token_flipped and skip action"
        );
        assert_eq!(state.current_player_index, 1);

        // Set round 2 (Night) before calling end_round so end_round transitions to Round 3 (Day)
        // and we can directly verify EarlyBird was NOT removed while human's TheRightMoment WAS removed.
        state.round = 2;
        state.time_of_day = TimeOfDay::Night;
        crate::end_turn::end_round(&mut state);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert_eq!(state.volkare.as_ref().unwrap().selected_tactic, None);
        assert!(
            state
                .available_tactics
                .contains(&TacticId::from(TACTIC_EARLY_BIRD)),
            "Volkare's tactic must NOT be added to removed_tactics"
        );
        assert!(
            !state
                .available_tactics
                .contains(&TacticId::from(TACTIC_THE_RIGHT_MOMENT)),
            "Human's tactic must be removed under TacticRemovalMode::AllUsed"
        );
        assert!(
            !state
                .tactics_selection_order
                .iter()
                .any(|id| is_volkare_actor(id.as_str())),
            "end_round must exclude VOLKARE_ACTOR_ID from tactics_selection_order"
        );
    }

    #[test]
    fn multiplayer_end_of_round_skip_skips_volkare_turn() {
        let mut state = create_two_player_game(55, Hero::Arythea, Hero::Tovak);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
            state.players[1].id.clone(),
        ];
        state.current_player_index = 0;
        // Mark Volkare's flipped token to prove `execute_volkare_turn` is NOT called during EoR skip.
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;

        // Player 0 announces End of Round and ends turn.
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AnnounceEndOfRound,
            epoch,
        )
        .unwrap();
        play_first_card_and_end_turn(&mut state, &mut undo, 0);

        assert_eq!(
            state.end_of_round_announced_by,
            Some(state.players[0].id.clone())
        );
        assert_eq!(
            state.current_player_index, 2,
            "Turn must advance past Volkare directly to player_1"
        );
        assert!(
            state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare turn execution must be skipped when end_of_round_announced_by is set"
        );
    }

    #[test]
    fn end_round_resets_volkare_flipped_token_and_tactic() {
        let mut state = create_two_player_game(59, Hero::Arythea, Hero::Tovak);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
            state.players[1].id.clone(),
        ];
        state.current_player_index = 0;
        {
            let v = state.volkare.as_mut().unwrap();
            v.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
            v.round_order_token_flipped = true;
        }

        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        let mut undo = UndoStack::new();

        // Player 0 announces End of Round and ends turn -> skips Volkare (flipped stays true).
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AnnounceEndOfRound,
            epoch,
        )
        .unwrap();
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert!(state.volkare.as_ref().unwrap().round_order_token_flipped);
        assert_eq!(state.current_player_index, 2);

        // Player 1 completes their final turn -> triggers end_round -> resets Volkare state.
        play_first_card_and_end_turn(&mut state, &mut undo, 1);
        assert_eq!(state.round, 2);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        let v = state.volkare.as_ref().unwrap();
        assert!(!v.round_order_token_flipped);
        assert_eq!(v.selected_tactic, None);
    }

    #[test]
    fn scenario_end_triggered_skips_volkare_turn() {
        let mut state = create_two_player_game(57, Hero::Arythea, Hero::Tovak);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
            state.players[1].id.clone(),
        ];
        state.current_player_index = 0;
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(2);
        state.end_of_round_announced_by = None;
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;

        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        let mut undo = UndoStack::new();
        play_first_card_and_end_turn(&mut state, &mut undo, 0);

        assert!(state.end_of_round_announced_by.is_none());
        assert_eq!(
            state.current_player_index, 2,
            "Turn must advance past Volkare directly to player_1"
        );
        assert!(
            state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare turn execution must be skipped when scenario_end_triggered is true"
        );
    }

    #[test]
    fn volkare_first_in_round_1_turn_order_after_slow_human_tactic() {
        let mut state = setup_solo_volkare_game(66, VolkareMovementMode::Moving);
        state.available_tactics = vec![
            TacticId::from(TACTIC_EARLY_BIRD),
            TacticId::from(TACTIC_GREAT_START),
        ];
        state.players[0].hand.clear();
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        // Great Start (#2) vs Early Bird (#1): Volkare is #1 and goes first in turn_order.
        // Mark flipped token to verify `execute_volkare_turn` actually ran on turn 1.
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_GREAT_START),
            },
            epoch,
        )
        .unwrap();

        assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
        assert_eq!(
            state.turn_order[0],
            PlayerId::from(VOLKARE_ACTOR_ID),
            "Volkare (#1) should sort ahead of Great Start (#2)"
        );
        assert_eq!(
            state.players[0].hand.len(),
            2,
            "Final selector's on-pick effects (Great Start draw 2) must be applied"
        );
        assert!(
            !state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare's turn 1 must execute automatically via advance_past_non_player_turns"
        );
        assert_eq!(
            state.current_player_index, 1,
            "current_player_index must advance past Volkare to human player"
        );
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            !legal.actions.is_empty(),
            "Human player must have legal actions after Volkare's turn 1"
        );
    }

    #[test]
    fn solo_interactive_skill_window_without_dummy_player() {
        let mut state = setup_solo_volkare_game(77, VolkareMovementMode::Moving);
        assert!(state.dummy_player.is_none());
        assert_eq!(state.players.len(), 1);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[0]
            .skills
            .push(SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER));
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.turn_number = 0;

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.interactive_skill_center.len(), 1);

        // End turn 0 -> turn 1: solo return window opens for the owner.
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert_eq!(state.turn_number, 1);
        assert_eq!(
            state.interactive_skill_center.len(),
            1,
            "Center skill must NOT be expired immediately as in multiplayer"
        );
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.contains(&LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            }),
            "Solo player must be able to return their own interactive skill on turn + 1"
        );

        // End turn 1 -> turn 2 without returning: solo window expires.
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert_eq!(state.turn_number, 2);
        assert!(
            state.interactive_skill_center.is_empty(),
            "Solo center skill must expire once turn > placement_turn + 1"
        );
    }

    #[test]
    fn client_state_projects_volkare_and_walls() {
        let mut state = setup_solo_volkare_game(88, VolkareMovementMode::Moving);
        {
            let v = state.volkare.as_mut().unwrap();
            v.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
            v.round_order_token_flipped = true;
        }
        let edge = HexEdge::new(HexCoord::new(0, 0), HexCoord::new(1, 0));
        state.map.walls.insert(edge);
        let client = crate::client_state::to_client_state(&state, &state.players[0].id);

        assert_eq!(client.map.walls, vec![edge]);
        let v = client.volkare.expect("client volkare should be projected");
        let true_v = state.volkare.as_ref().unwrap();
        assert_eq!(v.position, true_v.position);
        assert_eq!(v.movement_mode, true_v.movement_mode);
        assert_eq!(v.mana_die, true_v.mana_die);
        assert_eq!(v.selected_tactic, Some(TacticId::from(TACTIC_EARLY_BIRD)));
        assert!(v.round_order_token_flipped);
        assert!(!v.is_defeated);
    }

    #[test]
    fn game_state_volkare_serde_defaults_and_skips_none() {
        let state = create_solo_game(1, Hero::Arythea);
        assert!(state.volkare.is_none());
        let mut json = serde_json::to_value(&state).unwrap();
        assert!(
            json.get("volkare").is_none(),
            "volkare: None must be omitted from serialized GameState"
        );
        json.as_object_mut().unwrap().remove("volkare");
        let restored: GameState = serde_json::from_value(json).unwrap();
        assert!(restored.volkare.is_none());
    }
}

