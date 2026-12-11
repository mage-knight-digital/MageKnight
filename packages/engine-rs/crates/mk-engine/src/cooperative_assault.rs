//! Cooperative assault — proposal, response, cancel, and execution.
//!
//! In multiplayer, players adjacent to a city can jointly assault it. The initiator
//! proposes a distribution of garrison enemies among participants. Invitees accept
//! or decline. On full agreement, all participants' Round Order tokens are flipped,
//! garrison enemies are shuffled and distributed, and each participant enters combat
//! with their assigned enemy subset.

use std::collections::BTreeMap;

use mk_data::cards::CARD_WOUND;
use mk_types::enums::*;
use mk_types::hex::HexCoord;
use mk_types::ids::*;
use mk_types::state::*;

use crate::action_pipeline::ApplyError;
use crate::combat;

// =============================================================================
// Proposal
// =============================================================================

/// Apply a cooperative assault proposal.
///
/// Validates that:
/// - The city hex exists and has an unconquered city with garrison enemies
/// - The proposer is adjacent to the city
/// - The proposer hasn't taken an action this turn
/// - The proposer's Round Order token is not flipped
/// - All invitees are valid (adjacent, token not flipped, have non-wound cards)
/// - The distribution is valid (each participant ≥1 enemy, sum = garrison size)
pub fn apply_propose(
    state: &mut GameState,
    player_idx: usize,
    hex_coord: HexCoord,
    invited_player_idxs: &[usize],
    distribution: &[(usize, u32)],
) -> Result<(), ApplyError> {
    // Validate no existing proposal
    if state.pending_cooperative_assault.is_some() {
        return Err(ApplyError::InternalError(
            "CoopAssault: proposal already pending".into(),
        ));
    }

    // Validate city hex exists and has garrison
    let garrison_size = get_garrison_size(state, hex_coord)?;

    // Validate proposer is adjacent
    let proposer_pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: proposer has no position".into()))?;
    if !is_adjacent(proposer_pos, hex_coord) {
        return Err(ApplyError::InternalError(
            "CoopAssault: proposer not adjacent to city".into(),
        ));
    }

    // Validate proposer's space is not occupied by another player (FAQ S9)
    for (idx, other) in state.players.iter().enumerate() {
        if idx == player_idx {
            continue;
        }
        if other.position == Some(proposer_pos) {
            return Err(ApplyError::InternalError(
                "CoopAssault: cannot propose from a space occupied by another player".into(),
            ));
        }
    }

    // Validate proposer hasn't taken action
    if state.players[player_idx]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        return Err(ApplyError::InternalError(
            "CoopAssault: proposer has already taken action".into(),
        ));
    }

    // Validate proposer's token not flipped
    if state.players[player_idx]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "CoopAssault: proposer token is flipped".into(),
        ));
    }

    // Validate end of round not announced
    if state.end_of_round_announced_by.is_some() {
        return Err(ApplyError::InternalError(
            "CoopAssault: end of round announced".into(),
        ));
    }

    // Validate invitees
    for &inv_idx in invited_player_idxs {
        validate_invitee(state, inv_idx, hex_coord)?;
    }

    // Validate distribution
    validate_distribution(player_idx, invited_player_idxs, distribution, garrison_size)?;

    state.pending_cooperative_assault = Some(CooperativeAssaultProposal {
        proposer_idx: player_idx,
        hex_coord,
        invited_player_idxs: invited_player_idxs.to_vec(),
        distribution: distribution.to_vec(),
        accepted_player_idxs: Vec::new(),
    });

    Ok(())
}

// =============================================================================
// Response
// =============================================================================

/// Apply a response to a cooperative assault proposal.
///
/// If declining: clears the proposal.
/// If accepting: adds to accepted list. If all invitees have accepted,
/// executes the agreement (shuffle, distribute, enter combat).
pub fn apply_respond(
    state: &mut GameState,
    player_idx: usize,
    accept: bool,
) -> Result<bool, ApplyError> {
    let proposal = state
        .pending_cooperative_assault
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: no pending proposal".into()))?;

    // Validate player is an invited non-respondent
    if !proposal.invited_player_idxs.contains(&player_idx) {
        return Err(ApplyError::InternalError(
            "CoopAssault: player not invited".into(),
        ));
    }
    if proposal.accepted_player_idxs.contains(&player_idx) {
        return Err(ApplyError::InternalError(
            "CoopAssault: player already responded".into(),
        ));
    }

    if !accept {
        // Decline → clear proposal
        state.pending_cooperative_assault = None;
        return Ok(false);
    }

    // Accept
    let proposal = state.pending_cooperative_assault.as_mut().ok_or_else(|| {
        ApplyError::InternalError("CoopAssault: no pending proposal".into())
    })?;
    proposal.accepted_player_idxs.push(player_idx);

    // Check if all invitees have accepted
    let all_accepted = proposal
        .invited_player_idxs
        .iter()
        .all(|idx| proposal.accepted_player_idxs.contains(idx));

    if all_accepted {
        // Extract proposal data before consuming it
        let proposal = state.pending_cooperative_assault.take().ok_or_else(|| {
            ApplyError::InternalError("CoopAssault: no pending proposal".into())
        })?;
        execute_agreement(state, &proposal)?;
        return Ok(true);
    }

    Ok(false)
}

// =============================================================================
// Agreement execution
// =============================================================================

/// Execute the cooperative assault agreement.
///
/// 1. Flip Round Order tokens for all participants
/// 2. Shuffle garrison enemy tokens via RNG
/// 3. Distribute shuffled enemies by counts
/// 4. Enter fortified combat with enemy_assignments on CombatState
fn execute_agreement(
    state: &mut GameState,
    proposal: &CooperativeAssaultProposal,
) -> Result<(), ApplyError> {
    let hex_key = proposal.hex_coord.key();

    // 1. Flip Round Order tokens for invitees only (FAQ S17)
    // The proposer is taking their turn NOW, so they don't lose a future turn.
    // Only invitees lose their next turn.
    for &inv_idx in &proposal.invited_player_idxs {
        state.players[inv_idx]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    }

    // 2. Get garrison enemy tokens and shuffle
    let hex_state = state
        .map
        .hexes
        .get(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: city hex not found".into()))?;

    let city_color = hex_state.site.as_ref().and_then(|s| s.city_color);
    let mut enemy_tokens: Vec<EnemyTokenId> =
        hex_state.enemies.iter().map(|e| e.token_id.clone()).collect();

    state.rng.shuffle(&mut enemy_tokens);

    // 3. Distribute shuffled enemies by counts
    // Sort distribution by player index for deterministic assignment
    let mut sorted_dist = proposal.distribution.clone();
    sorted_dist.sort_by_key(|&(idx, _)| idx);

    let mut assignments: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut token_cursor = 0usize;

    for &(p_idx, count) in &sorted_dist {
        let player_id = state.players[p_idx].id.as_str().to_string();
        let mut player_enemies = Vec::new();
        for _ in 0..count {
            if token_cursor < enemy_tokens.len() {
                // Map to instance_id format "enemy_N"
                let instance_id = format!("enemy_{}", token_cursor);
                player_enemies.push(instance_id);
                token_cursor += 1;
            }
        }
        assignments.insert(player_id, player_enemies);
    }

    // 4. Enter fortified combat for the proposer (initiator)
    let entries: Vec<combat::CombatEnemyEntry> = enemy_tokens
        .iter()
        .map(|token| combat::CombatEnemyEntry::map_token(proposal.hex_coord, token.clone(), true))
        .collect();

    combat::execute_enter_combat_entries(
        state,
        proposal.proposer_idx,
        &entries,
        true, // fortified
        Some(proposal.hex_coord),
        combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            enemy_assignments: Some(assignments),
            city_color,
            ..Default::default()
        },
    )
    .map_err(|e| {
        ApplyError::InternalError(format!("CoopAssault: enter_combat failed: {:?}", e))
    })?;

    // Mark proposer as having taken action
    state.players[proposal.proposer_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    Ok(())
}

// =============================================================================
// Cancel
// =============================================================================

/// Cancel a cooperative assault proposal (initiator only).
pub fn apply_cancel(
    state: &mut GameState,
    player_idx: usize,
) -> Result<(), ApplyError> {
    let proposal = state
        .pending_cooperative_assault
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: no pending proposal".into()))?;

    if proposal.proposer_idx != player_idx {
        return Err(ApplyError::InternalError(
            "CoopAssault: only initiator can cancel".into(),
        ));
    }

    state.pending_cooperative_assault = None;
    Ok(())
}

// =============================================================================
// Helpers
// =============================================================================

/// Check if a player is adjacent to a hex.
pub(crate) fn is_adjacent(player_pos: HexCoord, target: HexCoord) -> bool {
    player_pos.neighbors().contains(&target)
}

/// Get the garrison size (number of enemies) for a city hex.
fn get_garrison_size(state: &GameState, hex_coord: HexCoord) -> Result<u32, ApplyError> {
    let hex_key = hex_coord.key();
    let hex_state = state
        .map
        .hexes
        .get(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: hex not found".into()))?;

    let site = hex_state
        .site
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: no site on hex".into()))?;

    if site.site_type != SiteType::City {
        return Err(ApplyError::InternalError(
            "CoopAssault: not a city hex".into(),
        ));
    }

    if site.is_conquered {
        return Err(ApplyError::InternalError(
            "CoopAssault: city already conquered".into(),
        ));
    }

    let enemy_count = hex_state.enemies.len() as u32;
    if enemy_count == 0 {
        return Err(ApplyError::InternalError(
            "CoopAssault: city has no garrison enemies".into(),
        ));
    }

    Ok(enemy_count)
}

/// Validate an invitee for a cooperative assault.
fn validate_invitee(
    state: &GameState,
    inv_idx: usize,
    city_hex: HexCoord,
) -> Result<(), ApplyError> {
    if inv_idx >= state.players.len() {
        return Err(ApplyError::InternalError(
            "CoopAssault: invitee index out of range".into(),
        ));
    }

    let invitee = &state.players[inv_idx];

    // Adjacent to city
    let inv_pos = invitee
        .position
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: invitee has no position".into()))?;
    if !is_adjacent(inv_pos, city_hex) {
        return Err(ApplyError::InternalError(
            "CoopAssault: invitee not adjacent to city".into(),
        ));
    }

    // Token not flipped
    if invitee
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "CoopAssault: invitee token is flipped".into(),
        ));
    }

    // Has non-wound cards in hand
    let has_non_wound = invitee.hand.iter().any(|c| c.as_str() != CARD_WOUND);
    if !has_non_wound {
        return Err(ApplyError::InternalError(
            "CoopAssault: invitee has no non-wound cards".into(),
        ));
    }

    Ok(())
}

/// Validate the enemy distribution.
fn validate_distribution(
    proposer_idx: usize,
    invited_player_idxs: &[usize],
    distribution: &[(usize, u32)],
    garrison_size: u32,
) -> Result<(), ApplyError> {
    // All participants must appear exactly once
    let mut all_participants = vec![proposer_idx];
    all_participants.extend_from_slice(invited_player_idxs);

    if distribution.len() != all_participants.len() {
        return Err(ApplyError::InternalError(
            "CoopAssault: distribution size mismatch".into(),
        ));
    }

    let mut total_count = 0u32;
    for &(p_idx, count) in distribution {
        if !all_participants.contains(&p_idx) {
            return Err(ApplyError::InternalError(
                "CoopAssault: distribution contains unknown participant".into(),
            ));
        }
        if count == 0 {
            return Err(ApplyError::InternalError(
                "CoopAssault: each participant must get ≥1 enemy".into(),
            ));
        }
        total_count += count;
    }

    if total_count != garrison_size {
        return Err(ApplyError::InternalError(format!(
            "CoopAssault: distribution sum {} != garrison size {}",
            total_count, garrison_size
        )));
    }

    Ok(())
}

/// Find eligible invitees for a cooperative assault on a city.
///
/// Returns player indices of other players who are adjacent to the city hex,
/// have their Round Order token unflipped, and have non-wound cards in hand.
pub fn find_eligible_invitees(
    state: &GameState,
    initiator_idx: usize,
    city_hex: HexCoord,
) -> Vec<usize> {
    let mut eligible = Vec::new();
    for (idx, player) in state.players.iter().enumerate() {
        if idx == initiator_idx {
            continue;
        }

        let pos = match player.position {
            Some(p) => p,
            None => continue,
        };

        if !is_adjacent(pos, city_hex) {
            continue;
        }

        if player
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
        {
            continue;
        }

        let has_non_wound = player.hand.iter().any(|c| c.as_str() != CARD_WOUND);
        if !has_non_wound {
            continue;
        }

        eligible.push(idx);
    }
    eligible
}

/// Generate all valid distributions of `garrison_size` enemies among participants.
///
/// Each participant must get at least 1 enemy. Returns (invited_player_idxs, distribution) pairs.
pub fn generate_distributions(
    initiator_idx: usize,
    invitees: &[usize],
    garrison_size: u32,
) -> Vec<Vec<(usize, u32)>> {
    let mut all_participants = vec![initiator_idx];
    all_participants.extend_from_slice(invitees);
    let n = all_participants.len();

    if garrison_size < n as u32 {
        return Vec::new(); // Can't give each participant at least 1
    }

    let remaining = garrison_size - n as u32; // After giving 1 each
    let mut results = Vec::new();
    let mut counts = vec![1u32; n]; // Start with 1 each

    // Generate all ways to distribute `remaining` among `n` participants
    distribute_remaining(&all_participants, &mut counts, remaining, 0, &mut results);

    results
}

/// Recursive helper to distribute remaining enemies among participants.
fn distribute_remaining(
    participants: &[usize],
    counts: &mut Vec<u32>,
    remaining: u32,
    start_idx: usize,
    results: &mut Vec<Vec<(usize, u32)>>,
) {
    if remaining == 0 {
        let dist: Vec<(usize, u32)> = participants
            .iter()
            .zip(counts.iter())
            .map(|(&idx, &count)| (idx, count))
            .collect();
        results.push(dist);
        return;
    }

    for i in start_idx..participants.len() {
        counts[i] += 1;
        distribute_remaining(participants, counts, remaining - 1, i, results);
        counts[i] -= 1;
    }
}

/// During cooperative damage assignment, resolve each owner in round order,
/// starting with the proposer. The turn index continues to identify the proposer.
pub fn cooperative_damage_assignee(state: &GameState) -> Option<usize> {
    let combat = state.combat.as_ref()?;
    if combat.phase != CombatPhase::AssignDamage {
        return None;
    }
    let assignments = combat.enemy_assignments.as_ref()?;
    state
        .turn_order
        .iter()
        .cycle()
        .skip(state.current_player_index as usize)
        .take(state.turn_order.len())
        .filter(|id| assignments.contains_key(id.as_str()))
        .filter_map(|id| state.players.iter().position(|player| player.id == *id))
        .find(|&index| {
            crate::combat_resolution::unassigned_attacks(
                combat,
                &state.players[index].id,
                &state.active_modifiers,
            )
            .next()
            .is_some()
        })
}
/// An enemy belongs to its assigned player, or to everyone in non-cooperative combat.
pub fn is_enemy_assigned_to_player(
    assignments: &Option<BTreeMap<String, Vec<String>>>,
    player_id: &str,
    enemy_instance_id: &str,
) -> bool {
    match assignments {
        None => true, // No assignments = solo/non-cooperative, all enemies visible
        Some(map) => map
            .get(player_id)
            .map(|ids| ids.iter().any(|id| id == enemy_instance_id))
            .unwrap_or(false),
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{
        CARD_BURNING_SHIELD, CARD_CHILL, CARD_ICE_BOLT, CARD_MANA_DRAW, CARD_MANA_STORM,
        CARD_MARCH, CARD_SHIELD_BASH, CARD_SWIFTNESS, CARD_SWORD_OF_JUSTICE,
    };
    use mk_data::enemies::{
        ENEMY_CROSSBOWMEN, ENEMY_GUARDSMEN, ENEMY_ICE_MAGES, ENEMY_PROWLERS,
        ENEMY_SKELETAL_WARRIORS, ENEMY_SWORDSMEN,
    };
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::scenarios::{
        first_reconnaissance_2p, SCENARIO_FIRST_RECONNAISSANCE_2P,
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    };
    use mk_data::skills::{SKILL_GOLDYX_SOURCE_OPENING, SKILL_TOVAK_WHO_NEEDS_MAGIC};
    use mk_data::tactics::TACTIC_PLANNING;
    use mk_data::units::{UNIT_AMOTEP_FREEZERS, UNIT_PEASANTS};
    use crate::setup::create_multiplayer_game;
    use mk_types::enums::Hero;
    use mk_types::legal_action::LegalAction;

    /// Different enemy token specs for varied garrison composition.
    const GARRISON_TOKENS: [(&str, u32, EnemyColor); 8] = [
        (ENEMY_GUARDSMEN, 1, EnemyColor::Gray),
        (ENEMY_PROWLERS, 1, EnemyColor::Gray),
        (ENEMY_CROSSBOWMEN, 1, EnemyColor::Gray),
        (ENEMY_SWORDSMEN, 1, EnemyColor::Gray),
        (ENEMY_GUARDSMEN, 2, EnemyColor::Gray),
        (ENEMY_PROWLERS, 2, EnemyColor::Gray),
        (ENEMY_CROSSBOWMEN, 2, EnemyColor::Gray),
        (ENEMY_SWORDSMEN, 2, EnemyColor::Gray),
    ];

    /// Set up a multiplayer game with a city hex at `city_pos` that has `garrison_count` enemies.
    fn setup_coop_game_with_heroes(
        city_pos: HexCoord,
        garrison_count: usize,
        heroes: &[Hero],
    ) -> GameState {
        let scenario_id = if heroes.len() == 2 {
            SCENARIO_FIRST_RECONNAISSANCE_2P
        } else {
            SCENARIO_FIRST_RECONNAISSANCE_3P
        };
        let mut state = create_multiplayer_game(42, heroes, first_reconnaissance_2p(), scenario_id);
        state.round_phase = RoundPhase::PlayerTurns;

        // Clear tactic selection state so players can act
        for player in &mut state.players {
            player.selected_tactic = Some(TacticId::from(TACTIC_PLANNING));
            player.flags.insert(PlayerFlags::TACTIC_FLIPPED);
        }

        // Place a city hex with varied garrison enemies
        let city_hex = HexState {
            coord: city_pos,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies: {
                let mut enemies = arrayvec::ArrayVec::new();
                for i in 0..garrison_count {
                    let (enemy_id, copy, color) = GARRISON_TOKENS[i % GARRISON_TOKENS.len()];
                    enemies.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)),
                        color,
                        is_revealed: true,
                    });
                }
                enemies
            },
            ruins_token: None,
            shield_tokens: Vec::new(),
        };
        state.map.hexes.insert(city_pos.key(), city_hex);

        state
    }

    /// Set up a two-player game with a city hex at `city_pos` that has `garrison_count` enemies.
    fn setup_coop_game(city_pos: HexCoord, garrison_count: usize) -> GameState {
        setup_coop_game_with_heroes(city_pos, garrison_count, &[Hero::Arythea, Hero::Tovak])
    }

    /// Place all players on distinct hexes adjacent to the city hex.
    fn place_players_adjacent(state: &mut GameState, city_pos: HexCoord) {
        let neighbors = city_pos.neighbors();
        for (idx, player) in state.players.iter_mut().enumerate() {
            player.position = Some(neighbors[idx]);
        }
    }

    // ---- Proposal validation ----

    #[test]
    fn propose_succeeds_with_valid_state() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_ok());
        assert!(state.pending_cooperative_assault.is_some());

        let proposal = state.pending_cooperative_assault.as_ref().unwrap();
        assert_eq!(proposal.proposer_idx, 0);
        assert_eq!(proposal.hex_coord, city_pos);
        assert_eq!(proposal.invited_player_idxs, vec![1]);
        assert_eq!(proposal.distribution, vec![(0, 1), (1, 1)]);
        assert!(proposal.accepted_player_idxs.is_empty());
    }

    #[test]
    fn propose_fails_when_not_adjacent() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        // Player 0 far away, player 1 adjacent
        state.players[0].position = Some(HexCoord::new(10, 10));
        let neighbors = city_pos.neighbors();
        state.players[1].position = Some(neighbors[0]);

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    #[test]
    fn propose_fails_when_invitee_not_adjacent() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        let neighbors = city_pos.neighbors();
        state.players[0].position = Some(neighbors[0]);
        state.players[1].position = Some(HexCoord::new(10, 10)); // Far away

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    #[test]
    fn propose_fails_when_end_of_round_announced() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.end_of_round_announced_by = Some(PlayerId::from("player_0"));

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    #[test]
    fn propose_fails_when_initiator_token_flipped() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.players[0]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    #[test]
    fn propose_fails_when_invitee_token_flipped() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    #[test]
    fn propose_fails_when_invitee_has_only_wounds() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        // Replace invitee's hand with all wounds
        state.players[1].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    #[test]
    fn propose_fails_when_initiator_has_taken_action() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    #[test]
    fn propose_fails_with_invalid_distribution_count() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 3);
        place_players_adjacent(&mut state, city_pos);

        // Sum doesn't equal garrison (3 != 2)
        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err());
    }

    // ---- Response flow ----

    #[test]
    fn accept_single_invitee_triggers_combat() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        let result = apply_respond(&mut state, 1, true).unwrap();
        assert!(result, "Should trigger combat on full agreement");
        assert!(state.pending_cooperative_assault.is_none());
        assert!(state.combat.is_some());
    }

    #[test]
    fn decline_clears_proposal() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        let result = apply_respond(&mut state, 1, false).unwrap();
        assert!(!result, "Decline should not trigger combat");
        assert!(state.pending_cooperative_assault.is_none());
        assert!(state.combat.is_none());
    }

    #[test]
    fn only_invitee_tokens_flipped_on_agreement() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Proposer (player 0) should NOT have their token flipped (FAQ S17)
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        // Invitee (player 1) should have their token flipped
        assert!(state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    }

    #[test]
    fn combat_state_has_enemy_assignments() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.enemy_assignments.is_some());
        let assignments = combat.enemy_assignments.as_ref().unwrap();
        // Each player should have 1 enemy assigned
        let p0_enemies = assignments.get("player_0").unwrap();
        let p1_enemies = assignments.get("player_1").unwrap();
        assert_eq!(p0_enemies.len(), 1);
        assert_eq!(p1_enemies.len(), 1);
        // No overlap
        assert_ne!(p0_enemies[0], p1_enemies[0]);
    }

    #[test]
    fn accepted_assault_waits_for_each_owners_damage() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        for _ in 0..2 {
            let legal = enumerate_legal_actions(&state, 0);
            assert!(legal.actions.contains(&LegalAction::EndCombatPhase));
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::EndCombatPhase,
                legal.epoch,
            )
            .unwrap();
        }
        let legal = enumerate_legal_actions(&state, 0);
        assert!(!legal.actions.contains(&LegalAction::EndCombatPhase));
        let proposer_wounds = state.players[0].wounds_received_this_turn.hand;
        assert!(proposer_wounds > 0);
        let view = crate::client_state::to_client_state(&state, &state.players[0].id);
        assert_eq!(view.current_player_id, state.players[1].id);

        let legal = enumerate_legal_actions(&state, 1);
        let damage = legal
            .actions
            .iter()
            .find(|action| matches!(action, LegalAction::AssignDamageToHero { .. }))
            .expect("invitee can take damage for their assigned enemy");
        apply_legal_action(&mut state, &mut undo, 1, damage, legal.epoch).unwrap();
        assert!(state.players[1].wounds_received_this_turn.hand > 0);
        assert_eq!(
            state.players[0].wounds_received_this_turn.hand,
            proposer_wounds
        );

        let legal = enumerate_legal_actions(&state, 0);
        assert!(legal.actions.contains(&LegalAction::EndCombatPhase));
        let view = crate::client_state::to_client_state(&state, &state.players[0].id);
        assert_eq!(view.current_player_id, state.players[0].id);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    }

    #[test]
    fn rejected_cooperative_phase_end_preserves_undo_history() {
        use crate::action_pipeline::apply_legal_action;
        use crate::undo::UndoStack;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

        let mut undo = UndoStack::new();
        undo.save(&state);
        let epoch = state.action_epoch;
        let result = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            epoch,
        );
        assert!(result.is_err());
        assert_eq!(state.action_epoch, epoch);
        assert_eq!(
            state.combat.as_ref().unwrap().phase,
            CombatPhase::AssignDamage
        );
        assert_eq!(undo.depth(), 1);
    }

    #[test]
    fn non_invited_player_cannot_respond() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        // Proposer (idx 0) is not invited, they initiated
        let result = apply_respond(&mut state, 0, true);
        assert!(result.is_err());
    }

    #[test]
    fn already_responded_cannot_re_respond() {
        let city_pos = HexCoord::new(2, 0);
        // Need 3+ enemies for 3 participants (but we only have 2 players for now)
        // Test with just 2 players — single accept triggers combat, so we can't re-respond
        // This tests the path where the player has already been added to accepted_player_idxs
        // We need a multi-invitee scenario... but we only have 2 players
        // So let's just check the error case directly
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        // First response triggers combat (single invitee), so try the error case manually
        // by pre-adding the player to accepted list
        state
            .pending_cooperative_assault
            .as_mut()
            .unwrap()
            .accepted_player_idxs
            .push(1);
        // Also add another fake invitee so we don't trigger full agreement
        state
            .pending_cooperative_assault
            .as_mut()
            .unwrap()
            .invited_player_idxs
            .push(99);

        let result = apply_respond(&mut state, 1, true);
        assert!(result.is_err());
    }

    // ---- Cancel ----

    #[test]
    fn initiator_can_cancel() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        let result = apply_cancel(&mut state, 0);
        assert!(result.is_ok());
        assert!(state.pending_cooperative_assault.is_none());
    }

    #[test]
    fn non_initiator_cannot_cancel() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        let result = apply_cancel(&mut state, 1);
        assert!(result.is_err());
        assert!(state.pending_cooperative_assault.is_some());
    }

    #[test]
    fn cancel_clears_state() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_cancel(&mut state, 0).unwrap();

        assert!(state.pending_cooperative_assault.is_none());
        assert!(state.combat.is_none());
    }

    // ---- Enemy distribution ----

    #[test]
    fn distribution_deterministic_with_seed() {
        let city_pos = HexCoord::new(2, 0);
        let mut state1 = setup_coop_game(city_pos, 4);
        place_players_adjacent(&mut state1, city_pos);
        let mut state2 = setup_coop_game(city_pos, 4);
        place_players_adjacent(&mut state2, city_pos);
        // Sync RNG
        state2.rng = state1.rng.clone();

        apply_propose(&mut state1, 0, city_pos, &[1], &[(0, 2), (1, 2)]).unwrap();
        apply_respond(&mut state1, 1, true).unwrap();

        apply_propose(&mut state2, 0, city_pos, &[1], &[(0, 2), (1, 2)]).unwrap();
        apply_respond(&mut state2, 1, true).unwrap();

        let a1 = state1.combat.as_ref().unwrap().enemy_assignments.as_ref().unwrap();
        let a2 = state2.combat.as_ref().unwrap().enemy_assignments.as_ref().unwrap();
        assert_eq!(a1, a2, "Same seed should produce same distribution");
    }

    #[test]
    fn distribution_sums_to_garrison() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 4);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 3)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let assignments = state
            .combat
            .as_ref()
            .unwrap()
            .enemy_assignments
            .as_ref()
            .unwrap();
        let total: usize = assignments.values().map(|v| v.len()).sum();
        assert_eq!(total, 4, "Total assigned should equal garrison size");
    }

    #[test]
    fn each_participant_gets_at_least_one() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 4);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 3)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let assignments = state
            .combat
            .as_ref()
            .unwrap()
            .enemy_assignments
            .as_ref()
            .unwrap();
        for (player_id, enemies) in assignments {
            assert!(
                !enemies.is_empty(),
                "Player {} should have at least 1 enemy",
                player_id
            );
        }
    }

    #[test]
    fn different_seeds_produce_different_enemy_ordering() {
        let city_pos = HexCoord::new(2, 0);

        // The shuffle changes which real enemy each instance_id maps to.
        // Compare the enemy_id ordering in combat.enemies across different seeds.
        let mut found_difference = false;
        for seed_offset in 0..100 {
            let mut state1 = setup_coop_game(city_pos, 4);
            place_players_adjacent(&mut state1, city_pos);
            state1.rng = mk_types::rng::RngState::new(100 + seed_offset);

            let mut state2 = setup_coop_game(city_pos, 4);
            place_players_adjacent(&mut state2, city_pos);
            state2.rng = mk_types::rng::RngState::new(200 + seed_offset);

            apply_propose(&mut state1, 0, city_pos, &[1], &[(0, 2), (1, 2)]).unwrap();
            apply_respond(&mut state1, 1, true).unwrap();

            apply_propose(&mut state2, 0, city_pos, &[1], &[(0, 2), (1, 2)]).unwrap();
            apply_respond(&mut state2, 1, true).unwrap();

            let ids1: Vec<&str> = state1.combat.as_ref().unwrap().enemies
                .iter().map(|e| e.enemy_id.as_str()).collect();
            let ids2: Vec<&str> = state2.combat.as_ref().unwrap().enemies
                .iter().map(|e| e.enemy_id.as_str()).collect();
            if ids1 != ids2 {
                found_difference = true;
                break;
            }
        }
        assert!(
            found_difference,
            "Different seeds should produce different enemy orderings"
        );
    }

    // ---- Combat filtering ----

    #[test]
    fn null_assignments_means_all_enemies_visible() {
        assert!(is_enemy_assigned_to_player(&None, "player_0", "enemy_0"));
        assert!(is_enemy_assigned_to_player(&None, "player_0", "enemy_5"));
    }

    #[test]
    fn assigned_enemies_visible_to_owner() {
        let mut assignments = BTreeMap::new();
        assignments.insert(
            "player_0".to_string(),
            vec!["enemy_0".to_string(), "enemy_2".to_string()],
        );
        assignments.insert("player_1".to_string(), vec!["enemy_1".to_string()]);

        let assignments = Some(assignments);
        assert!(is_enemy_assigned_to_player(
            &assignments,
            "player_0",
            "enemy_0"
        ));
        assert!(is_enemy_assigned_to_player(
            &assignments,
            "player_0",
            "enemy_2"
        ));
        assert!(!is_enemy_assigned_to_player(
            &assignments,
            "player_0",
            "enemy_1"
        ));
        assert!(is_enemy_assigned_to_player(
            &assignments,
            "player_1",
            "enemy_1"
        ));
        assert!(!is_enemy_assigned_to_player(
            &assignments,
            "player_1",
            "enemy_0"
        ));
    }

    // ---- Generate distributions ----

    #[test]
    fn generate_distributions_basic() {
        let dists = generate_distributions(0, &[1], 2);
        assert_eq!(dists.len(), 1);
        assert_eq!(dists[0], vec![(0, 1), (1, 1)]);
    }

    #[test]
    fn generate_distributions_three_enemies_two_players() {
        let dists = generate_distributions(0, &[1], 3);
        assert_eq!(dists.len(), 2);
        // (2,1) and (1,2)
        assert!(dists.contains(&vec![(0, 2), (1, 1)]));
        assert!(dists.contains(&vec![(0, 1), (1, 2)]));
    }

    #[test]
    fn generate_distributions_fewer_than_participants() {
        // 1 enemy, 2 players — impossible
        let dists = generate_distributions(0, &[1], 1);
        assert!(dists.is_empty());
    }

    // ---- Fortified combat ----

    #[test]
    fn combat_is_fortified_after_agreement() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let combat = state.combat.as_ref().unwrap();
        assert!(
            combat.is_at_fortified_site,
            "City combat should be fortified"
        );
    }

    // ---- Legal enumeration ----

    #[test]
    fn propose_enumerated_when_eligible() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let propose_count = actions
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. }))
            .count();
        assert!(
            propose_count > 0,
            "Should have at least one Propose action"
        );
    }

    #[test]
    fn accept_decline_enumerated_for_invitee_out_of_turn() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        // Player 1 is NOT the active player (player 0 is), but should get response actions
        let actions = crate::legal_actions::enumerate_legal_actions(&state, 1);
        let accepts: Vec<_> = actions
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::RespondToCooperativeProposal { accept: true }))
            .collect();
        let declines: Vec<_> = actions
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::RespondToCooperativeProposal { accept: false }))
            .collect();
        assert_eq!(accepts.len(), 1, "Should have Accept action");
        assert_eq!(declines.len(), 1, "Should have Decline action");
        assert_eq!(actions.actions.len(), 2, "Should only have response actions");
    }

    #[test]
    fn cancel_enumerated_for_initiator() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let cancel_count = actions
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::CancelCooperativeProposal))
            .count();
        assert_eq!(cancel_count, 1, "Initiator should have Cancel action");
    }

    #[test]
    fn pending_proposal_limits_proposer_to_withdrawing_it() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        let mut undo = crate::undo::UndoStack::new();

        let propose = crate::legal_actions::enumerate_legal_actions(&state, 0)
            .actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. }))
            .expect("proposer is eligible");
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, &propose, epoch)
            .unwrap();

        let pending =
            crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        assert_eq!(
            pending,
            vec![LegalAction::CancelCooperativeProposal, LegalAction::Undo],
            "moving, fighting, or ending the turn would leave invitees answering a stale proposal"
        );

        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::CancelCooperativeProposal,
            epoch,
        )
        .unwrap();
        let resumed =
            crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        assert!(resumed.contains(&propose), "cancelling restores the normal turn");
    }

    #[test]
    fn propose_not_enumerated_when_no_eligible_invitees() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        let neighbors = city_pos.neighbors();
        state.players[0].position = Some(neighbors[0]);
        // Player 1 is far away — not adjacent to city
        state.players[1].position = Some(HexCoord::new(10, 10));

        let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let propose_count = actions
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. }))
            .count();
        assert_eq!(propose_count, 0, "No eligible invitees → no propose actions");
    }

    // ---- Combat filtering via legal actions ----

    #[test]
    fn block_only_assigned_enemies() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Set combat phase to Block and give player 0 enough block
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].combat_accumulator.block_elements = ElementalValues {
            physical: 100,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };

        let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);

        // Player 0 should only see block options for their assigned enemy
        let p0_assigned = state
            .combat
            .as_ref()
            .unwrap()
            .enemy_assignments
            .as_ref()
            .unwrap()
            .get("player_0")
            .unwrap();

        for action in &actions.actions {
            if let LegalAction::DeclareBlock {
                enemy_instance_id, ..
            } = action
            {
                assert!(
                    p0_assigned.iter().any(|id| id == enemy_instance_id.as_str()),
                    "Block target {} should be assigned to player_0",
                    enemy_instance_id
                );
            }
        }
    }

    #[test]
    fn damage_only_assigned_enemies() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Set combat phase to AssignDamage
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

        let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);

        // Should only see damage options for player 0's assigned enemy
        let p0_assigned = state
            .combat
            .as_ref()
            .unwrap()
            .enemy_assignments
            .as_ref()
            .unwrap()
            .get("player_0")
            .unwrap();

        for action in &actions.actions {
            let enemy_idx = match action {
                LegalAction::AssignDamageToHero { enemy_index, .. } => *enemy_index,
                LegalAction::AssignDamageToUnit { enemy_index, .. } => *enemy_index,
                _ => continue,
            };
            let enemy = &state.combat.as_ref().unwrap().enemies[enemy_idx];
            assert!(
                p0_assigned.iter().any(|id| id == enemy.instance_id.as_str()),
                "Damage target {} should be assigned to player_0",
                enemy.instance_id
            );
        }
    }

    // ---- FAQ S9: Same-space proposal restriction ----

    #[test]
    fn propose_fails_when_proposer_space_occupied() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        let neighbors = city_pos.neighbors();
        // Both players on the SAME hex (adjacent to city)
        state.players[0].position = Some(neighbors[0]);
        state.players[1].position = Some(neighbors[0]);

        let result = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(result.is_err(), "Should reject proposal when space is occupied by another player");
    }

    #[test]
    fn propose_not_enumerated_when_space_occupied() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        let neighbors = city_pos.neighbors();
        // Both players on the same hex adjacent to city
        state.players[0].position = Some(neighbors[0]);
        state.players[1].position = Some(neighbors[0]);

        let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let propose_count = actions
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. }))
            .count();
        assert_eq!(propose_count, 0, "Should not enumerate propose when space is occupied");
    }

    // ---- FAQ S17: Turn skip for flipped-token invitees ----

    #[test]
    fn invitee_turn_skipped_after_assault() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        // Player 0 is current active player
        state.current_player_index = 0;
        state.turn_order = vec![
            state.players[0].id.clone(),
            state.players[1].id.clone(),
        ];

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Clear combat so we can test turn advancement
        state.combat = None;

        // Player 1's token is flipped — advancing from player 0 should skip player 1
        // and wrap back to player 0
        let result = crate::end_turn::advance_turn_pub(&mut state, 0);
        match result {
            crate::end_turn::EndTurnResult::NextPlayer { next_player_idx } => {
                assert_eq!(next_player_idx, 0, "Should skip flipped-token player 1 and return to player 0");
            }
            other => panic!("Expected NextPlayer, got {:?}", other),
        }
    }

    #[test]
    fn proposer_turn_not_skipped() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Proposer (player 0) should NOT have flipped token
        assert!(
            !state.players[0].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
            "Proposer should not have flipped token"
        );
    }

    #[test]
    fn invitee_token_cleared_after_skip() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        state.current_player_index = 0;
        state.turn_order = vec![
            state.players[0].id.clone(),
            state.players[1].id.clone(),
        ];

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Clear combat so advance_turn works
        state.combat = None;

        // Token should be flipped before advance
        assert!(state.players[1].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));

        // Advance turn — skips player 1
        crate::end_turn::advance_turn_pub(&mut state, 0);

        // After being skipped, player 1's token should be cleared
        assert!(
            !state.players[1].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
            "Token should be cleared after being skipped"
        );
    }

    #[test]
    fn accepted_assault_sets_context_city_color_and_required_for_conquest() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        let expected_city_color = state
            .map
            .hexes
            .get(&city_pos.key())
            .and_then(|h| h.site.as_ref())
            .and_then(|s| s.city_color);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.combat_context, CombatContext::CooperativeAssault);
        assert_eq!(combat.city_color, expected_city_color);
        assert!(combat.enemies.iter().all(|e| e.is_required_for_conquest));
    }

    #[test]
    fn cooperative_enemy_modifier_isolated_by_player_ownership() {
        use mk_types::modifier::*;

        const CARD_BATTLE_VERSES: &str = "battle_verses";
        const MOD_ID: &str = "coop_all_enemies_debuff";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let combat = state.combat.as_ref().unwrap();
        let assignments = combat.enemy_assignments.as_ref().unwrap();
        let p0_enemy_inst = assignments.get(p0_id.as_str()).unwrap()[0].clone();
        let p1_enemy_inst = assignments.get(p1_id.as_str()).unwrap()[0].clone();

        let p0_enemy = combat
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == p0_enemy_inst)
            .unwrap()
            .clone();
        let p1_enemy = combat
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == p1_enemy_inst)
            .unwrap()
            .clone();
        let p0_def = mk_data::enemies::get_enemy(p0_enemy.enemy_id.as_str()).unwrap();
        let p1_def = mk_data::enemies::get_enemy(p1_enemy.enemy_id.as_str()).unwrap();

        let base_p0 = crate::combat_resolution::effective_enemy_attack(
            combat,
            &p0_enemy,
            p0_def,
            0,
            &state.active_modifiers,
            &p0_id,
        )
        .damage;
        let base_p1 = crate::combat_resolution::effective_enemy_attack(
            combat,
            &p1_enemy,
            p1_def,
            0,
            &state.active_modifiers,
            &p1_id,
        )
        .damage;

        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from(MOD_ID),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BATTLE_VERSES),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllEnemies,
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Attack,
                amount: -2,
                minimum: 0,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: p0_id.clone(),
        });

        let combat = state.combat.as_ref().unwrap();
        let after_p0 = crate::combat_resolution::effective_enemy_attack(
            combat,
            &p0_enemy,
            p0_def,
            0,
            &state.active_modifiers,
            &p0_id,
        )
        .damage;
        let after_p1 = crate::combat_resolution::effective_enemy_attack(
            combat,
            &p1_enemy,
            p1_def,
            0,
            &state.active_modifiers,
            &p1_id,
        )
        .damage;

        assert_eq!(after_p0, base_p0.saturating_sub(2));
        assert_eq!(after_p1, base_p1);
    }

    #[test]
    fn end_combat_resets_coop_participants_combat_state() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;

        const INST_P0: &str = "unit_p0";
        const INST_P1: &str = "unit_p1";
        const SKILL_TEST: &str = "test_combat_skill";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        for (idx, inst_id) in [(0usize, INST_P0), (1usize, INST_P1)] {
            state.players[idx].combat_accumulator.attack.normal = 3;
            state.players[idx].units.push(PlayerUnit {
                instance_id: mk_types::ids::UnitInstanceId::from(inst_id),
                unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
                level: 1,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: true,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
            state.players[idx]
                .skill_cooldowns
                .used_this_combat
                .push(mk_types::ids::SkillId::from(SKILL_TEST));
        }

        // Fast-forward to Attack phase and end combat cleanly via pipeline
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            for enemy in &mut combat.enemies {
                enemy.is_defeated = true;
            }
        }
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions(&state, 0);
        assert!(legal.actions.contains(&LegalAction::EndCombatPhase));
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, legal.epoch)
            .unwrap();

        assert!(state.combat.is_none());
        for idx in [0usize, 1usize] {
            assert_eq!(state.players[idx].combat_accumulator, CombatAccumulator::default());
            assert!(!state.players[idx].units[0].used_resistance_this_combat);
            assert!(state.players[idx].skill_cooldowns.used_this_combat.is_empty());
        }
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN));
        assert!(!state.players[1]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN));
    }

    #[test]
    fn dueling_cannot_target_other_players_enemy_in_coop_assault() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::skills::SKILL_WOLFHAWK_DUELING;
        use mk_types::ids::SkillId;
        use mk_types::modifier::*;

        const MOD_SKIP_P0: &str = "skip_p0_enemy";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        state.players[0].skills.push(SkillId::from(SKILL_WOLFHAWK_DUELING));
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        let legal_before = enumerate_legal_actions(&state, 0);
        assert!(
            legal_before
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_DUELING)),
            "Dueling must enumerate in Block phase when player 0's own enemy is eligible"
        );

        let p0_id = state.players[0].id.clone();
        let p0_enemy_id = state
            .combat
            .as_ref()
            .unwrap()
            .enemy_assignments
            .as_ref()
            .unwrap()
            .get(p0_id.as_str())
            .unwrap()[0]
            .clone();

        // Skip player 0's own enemy so only player 1's enemy remains unskipped.
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from(MOD_SKIP_P0),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_ICE_BOLT),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: p0_enemy_id,
            },
            effect: ModifierEffect::EnemySkipAttack,
            created_at_round: 1,
            created_by_player_id: p0_id,
        });

        // Player 0 must not enumerate or apply Dueling against player 1's enemy.
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_DUELING)),
            "Dueling must not enumerate when acting player has no eligible assigned enemy"
        );
        let mut undo = UndoStack::new();
        assert!(
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::UseSkill {
                    skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
                },
                legal.epoch,
            )
            .is_err(),
            "Dueling execution must reject targeting another player's assigned enemy"
        );
    }

    #[test]
    fn resistance_removal_scoped_to_player_in_cooperative_assault() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions_with_undo;
        use crate::undo::UndoStack;
        use mk_types::ids::{EnemyId, ModifierId, UnitId, UnitInstanceId};
        use mk_types::modifier::*;
        use mk_types::pending::SelectEnemyTemplate;

        const UNIT_P1_AF: &str = "unit_p1_af";
        const MOD_P0_ALL_ICE: &str = "mod_p0_all_ice";
        const MOD_P0_SELF_FIRE: &str = "mod_p0_self_fire";
        const MOD_P1_BURNING_SHIELD: &str = "mod_p1_burning_shield";
        const MOD_P1_SHIELD_BASH: &str = "mod_p1_shield_bash";
        const MOD_P1_ONE_ICE: &str = "mod_p1_one_ice";
        const FREEZE_ABILITY: usize = 2;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let (p0_enemy_id, p1_enemy_id) = {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Block;
            let assignments = combat.enemy_assignments.as_ref().unwrap().clone();
            let p0_e = assignments.get(p0_id.as_str()).unwrap()[0].clone();
            let p1_e = assignments.get(p1_id.as_str()).unwrap()[0].clone();
            for enemy in &mut combat.enemies {
                enemy.enemy_id = EnemyId::from(ENEMY_ICE_MAGES);
                enemy.attacks_blocked = vec![false];
                enemy.attacks_damage_assigned = vec![false];
                enemy.is_blocked = false;
                enemy.is_defeated = false;
            }
            (p0_e, p1_e)
        };

        // Player 0 removes Ice resistance with AllEnemies scope and Fire resistance with SelfScope.
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_P0_ALL_ICE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SWORD_OF_JUSTICE),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllEnemies,
            effect: ModifierEffect::RemoveIceResistance,
            created_at_round: state.round,
            created_by_player_id: p0_id.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_P0_SELF_FIRE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_CHILL),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RemoveFireResistance,
            created_at_round: state.round,
            created_by_player_id: p0_id.clone(),
        });

        // Player 0 sees their own Ice resistance removal.
        let ice_template = SelectEnemyTemplate {
            exclude_resistance: Some(ResistanceElement::Ice),
            ..SelectEnemyTemplate::new()
        };
        assert_eq!(
            crate::select_enemy::select_enemy_eligible_ids(
                &state,
                0,
                state.combat.as_ref().unwrap(),
                &ice_template,
            ),
            vec![p0_enemy_id]
        );

        // Give Player 1 Amotep Freezers, Chill, Blue mana, and Shield Bash.
        state.players[1].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_P1_AF),
            unit_id: UnitId::from(UNIT_AMOTEP_FREEZERS),
            level: mk_data::units::get_unit(UNIT_AMOTEP_FREEZERS).unwrap().level,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[1].hand = vec![CardId::from(CARD_CHILL)];
        state.players[1].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[1].combat_accumulator.block_elements = ElementalValues {
            physical: 0,
            fire: 10,
            ice: 0,
            cold_fire: 0,
        };
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_P1_SHIELD_BASH),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SHIELD_BASH),
                player_id: p1_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ShieldBashArmorReduction,
            created_at_round: state.round,
            created_by_player_id: p1_id.clone(),
        });

        // Player 0's AllEnemies Ice removal must NOT leak to Player 1:
        // 1) select_enemy / Amotep Freezers Freeze must not be offered to Player 1.
        state.turn_order = vec![p0_id, p1_id.clone()];
        state.current_player_index = 1;
        let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
        assert!(
            !p1_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index }
                if unit_instance_id.as_str() == UNIT_P1_AF && *ability_index == FREEZE_ABILITY
            )),
            "Player 0's AllEnemies Ice removal must not unlock Player 1's Amotep Freezers Freeze"
        );
        // 2) Chill basic for Player 1 must fizzle (0 eligible targets).
        {
            let mut chill_state = state.clone();
            let mut chill_undo = UndoStack::new();
            let chill_action = p1_legal
                .actions
                .iter()
                .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CHILL))
                .expect("Chill basic should be playable by Player 1")
                .clone();
            apply_legal_action(&mut chill_state, &mut chill_undo, 1, &chill_action, p1_legal.epoch)
                .unwrap();
            assert!(
                !chill_state
                    .active_modifiers
                    .iter()
                    .any(|m| matches!(m.effect, ModifierEffect::EnemySkipAttack)),
                "Player 0's AllEnemies Ice removal must not let Player 1's Chill target Player 1's Ice Mages"
            );
        }
        // 3) Shield Bash for Player 1 must not trigger when blocking Ice Mages.
        {
            let mut bash_state = state.clone();
            let mut bash_undo = UndoStack::new();
            apply_legal_action(
                &mut bash_state,
                &mut bash_undo,
                1,
                &LegalAction::DeclareBlock {
                    enemy_instance_id: CombatInstanceId::from(p1_enemy_id.as_str()),
                    attack_index: 0,
                },
                p1_legal.epoch,
            )
            .unwrap();
            assert!(
                !bash_state.active_modifiers.iter().any(|m| matches!(
                    &m.effect,
                    ModifierEffect::EnemyStat { stat: EnemyStat::Armor, .. }
                )),
                "Player 0's AllEnemies Ice removal must not allow Player 1's Shield Bash on Ice Mages"
            );
        }
        // 4) Player 0's SelfScope Fire removal must NOT let Player 1's Burning Shield destroy
        //    a Fire-resistant enemy assigned to Player 1.
        {
            let mut bs_state = state.clone();
            let mut bs_undo = UndoStack::new();
            {
                let combat = bs_state.combat.as_mut().unwrap();
                let p1_enemy = combat
                    .enemies
                    .iter_mut()
                    .find(|e| e.instance_id.as_str() == p1_enemy_id)
                    .unwrap();
                p1_enemy.enemy_id = EnemyId::from(ENEMY_SKELETAL_WARRIORS);
            }
            bs_state.players[1].combat_accumulator.block_elements = ElementalValues {
                physical: 5,
                fire: 0,
                ice: 0,
                cold_fire: 0,
            };
            bs_state.active_modifiers.push(ActiveModifier {
                id: ModifierId::from(MOD_P1_BURNING_SHIELD),
                source: ModifierSource::Card {
                    card_id: CardId::from(CARD_BURNING_SHIELD),
                    player_id: p1_id.clone(),
                },
                duration: ModifierDuration::Combat,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::BurningShieldActive {
                    mode: BurningShieldMode::Destroy,
                    block_value: 4,
                    attack_value: 0,
                },
                created_at_round: bs_state.round,
                created_by_player_id: p1_id.clone(),
            });
            let epoch = bs_state.action_epoch;
            apply_legal_action(
                &mut bs_state,
                &mut bs_undo,
                1,
                &LegalAction::DeclareBlock {
                    enemy_instance_id: CombatInstanceId::from(p1_enemy_id.as_str()),
                    attack_index: 0,
                },
                epoch,
            )
            .unwrap();
            let p1_enemy = bs_state
                .combat
                .as_ref()
                .unwrap()
                .enemies
                .iter()
                .find(|e| e.instance_id.as_str() == p1_enemy_id)
                .unwrap();
            assert!(
                !p1_enemy.is_defeated,
                "Player 0's SelfScope Fire removal must not let Player 1's Burning Shield destroy Skeletal Warriors"
            );
        }

        // 5) When Player 1 applies their own RemoveIceResistance on p1_enemy_id,
        //    Player 1's Amotep Freezers Freeze IS offered and Shield Bash DOES apply.
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_P1_ONE_ICE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_CHILL),
                player_id: p1_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: p1_enemy_id.clone(),
            },
            effect: ModifierEffect::RemoveIceResistance,
            created_at_round: state.round,
            created_by_player_id: p1_id,
        });
        let p1_legal_after = enumerate_legal_actions_with_undo(&state, 1, &UndoStack::new());
        assert!(
            p1_legal_after.actions.iter().any(|a| matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index }
                if unit_instance_id.as_str() == UNIT_P1_AF && *ability_index == FREEZE_ABILITY
            )),
            "Player 1's own RemoveIceResistance should unlock Player 1's Amotep Freezers Freeze"
        );
        let mut bash_undo = UndoStack::new();
        apply_legal_action(
            &mut state,
            &mut bash_undo,
            1,
            &LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from(p1_enemy_id.as_str()),
                attack_index: 0,
            },
            p1_legal_after.epoch,
        )
        .unwrap();
        // Ice Mages has 5 Ice + 2 Blue City bonus = 7 attack; 10 Fire block gives 3 excess.
        assert!(
            state.active_modifiers.iter().any(|m| matches!(
                &m.effect,
                ModifierEffect::EnemyStat { stat: EnemyStat::Armor, amount: -3, .. }
            )),
            "Player 1's own RemoveIceResistance should allow Player 1's Shield Bash (-3 armor)"
        );
    }

    // ---- Cooperative Assault Source Dice Sharing (#473) ----

    fn make_source_dice(specs: &[(&str, ManaColor, bool)]) -> Vec<SourceDie> {
        specs
            .iter()
            .map(|&(id, color, is_depleted)| SourceDie {
                id: SourceDieId::from(id),
                color,
                is_depleted,
                taken_by_player_id: None,
            })
            .collect()
    }

    fn find_die<'a>(state: &'a GameState, die_id: &str) -> &'a SourceDie {
        state
            .source
            .dice
            .iter()
            .find(|d| d.id.as_str() == die_id)
            .expect("source die should exist")
    }

    /// If `play_card` opened a `ManaSourceSelect` choice, select the payment matching `predicate`.
    fn resolve_mana_source_choice_if_pending(
        state: &mut GameState,
        player_idx: usize,
        predicate: impl Fn(&mk_types::pending::CardManaPayment) -> bool,
    ) {
        use mk_types::pending::{ActivePending, ChoiceResolution};
        let choice_idx = match &state.players[player_idx].pending.active {
            Some(ActivePending::Choice(choice)) => match &choice.resolution {
                ChoiceResolution::ManaSourceSelect { payments, .. } => Some(
                    payments
                        .iter()
                        .position(predicate)
                        .expect("expected matching mana payment option in ManaSourceSelect"),
                ),
                _ => None,
            },
            _ => None,
        };
        if let Some(idx) = choice_idx {
            crate::effect_queue::resolve_pending_choice(state, player_idx, idx).unwrap();
        }
    }

    fn is_token_payment(payment: &mk_types::pending::CardManaPayment) -> bool {
        matches!(
            payment,
            mk_types::pending::CardManaPayment::Single(
                mk_types::pending::CardManaSource::Spend(info)
            ) if info.source_type == ManaSourceType::Token
        )
    }

    #[test]
    fn coop_initiator_used_die_before_assault_gets_no_extra_free_die() {
        use crate::action_pipeline::apply_legal_action;
        use crate::card_play::{play_card, CardPlayError};
        use crate::legal_actions::enumerate_legal_actions;
        use crate::mana;
        use crate::undo::UndoStack;
        use mk_types::ids::ModifierId;
        use mk_types::modifier::*;

        const DIE_0: &str = "die_0";
        const DIE_1: &str = "die_1";
        const DIE_2: &str = "die_2";
        const DIE_3: &str = "die_3";
        const MOD_GOLD_NIGHT: &str = "p0_allow_gold_at_night";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;

        state.source.dice = make_source_dice(&[
            (DIE_0, ManaColor::Green, false),
            (DIE_1, ManaColor::White, false),
            (DIE_2, ManaColor::Red, false),
            (DIE_3, ManaColor::Blue, false),
        ]);

        let p0_id = state.players[0].id.clone();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_MANA_DRAW),
        ];
        state.players[0].crystals = Crystals::default();
        // Seed a non-White pre-assault mana token and Turn modifier to verify agreement preserves both
        // without masking White-powered Swiftness checks in combat.
        state.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_GOLD_NIGHT),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MANA_DRAW),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::AllowGoldAtNight,
            },
            created_at_round: state.round,
            created_by_player_id: p0_id.clone(),
        });

        // Pre-assault: Initiator spends 1 Green Source die (DIE_0) to play March powered.
        let mut undo = UndoStack::new();
        let legal_pre = enumerate_legal_actions(&state, 0);
        let play_march = legal_pre
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH))
            .expect("March powered should be legal using Green Source die")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &play_march, legal_pre.epoch).unwrap();

        assert!(state.players[0].flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));
        assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_0)]);
        assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));
        assert!(!mana::is_in_source(&state, find_die(&state, DIE_0)));
        assert_eq!(mana::source_dice_remaining(&state, 0, false), 0);

        // Proposing cooperative assault must remain legal after using a Source die pre-assault.
        let legal_propose = enumerate_legal_actions(&state, 0);
        let propose_action = legal_propose
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::ProposeCooperativeAssault { hex_coord, .. }
                    if *hex_coord == city_pos
                )
            })
            .expect("USED_MANA_FROM_SOURCE must not block proposing cooperative assault")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &propose_action, legal_propose.epoch)
            .unwrap();

        let legal_resp = enumerate_legal_actions(&state, 1);
        let accept = legal_resp
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::RespondToCooperativeProposal { accept: true }))
            .expect("Invitee should be able to accept proposal")
            .clone();
        apply_legal_action(&mut state, &mut undo, 1, &accept, legal_resp.epoch).unwrap();

        assert_eq!(
            state.combat.as_ref().unwrap().combat_context,
            CombatContext::CooperativeAssault
        );

        // FAQ S13: Initiator gets NO second free Source die during the assault; pre-assault
        // die hold, tokens, and Turn modifiers remain intact.
        assert_eq!(mana::source_dice_remaining(&state, 0, false), 0);
        assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));
        assert!(!mana::is_in_source(&state, find_die(&state, DIE_0)));
        assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_0)]);
        assert!(state.players[0].flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert!(crate::modifiers::is_rule_active(
            &state,
            0,
            RuleOverride::AllowGoldAtNight
        ));

        // Even though DIE_1 (White) is in Source and Swiftness powered is valid in RangedSiege,
        // initiator cannot power Swiftness without an extra Source die allowance.
        let legal_combat = enumerate_legal_actions(&state, 0);
        assert!(
            !legal_combat
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS)),
            "Initiator must not be offered powered Swiftness from a second free Source die"
        );
        let swiftness_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_SWIFTNESS)
            .unwrap();
        assert_eq!(
            play_card(&mut state, 0, swiftness_idx, true, None).unwrap_err(),
            CardPlayError::ManaSourceRequired
        );

        // Invitee has not spent a Source die yet and enters with 1 free shared die.
        assert_eq!(mana::source_dice_remaining(&state, 1, false), 1);

        // Positive control: explicit ExtraSourceDie (Mana Draw basic) unlocks powering Swiftness with DIE_1.
        let play_mana_draw = legal_combat
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW))
            .expect("Mana Draw basic should be playable in combat")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &play_mana_draw, legal_combat.epoch).unwrap();

        assert_eq!(mana::source_dice_remaining(&state, 0, false), 1);
        let legal_after_draw = enumerate_legal_actions(&state, 0);
        let play_swiftness = legal_after_draw
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS))
            .expect("ExtraSourceDie should unlock powering Swiftness with DIE_1")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &play_swiftness, legal_after_draw.epoch)
            .unwrap();

        assert_eq!(
            state.players[0].used_die_ids,
            vec![SourceDieId::from(DIE_0), SourceDieId::from(DIE_1)]
        );
        assert_eq!(find_die(&state, DIE_1).taken_by_player_id.as_ref(), Some(&p0_id));
        assert_eq!(mana::source_dice_remaining(&state, 0, false), 0);
    }

    #[test]
    fn coop_each_participant_gets_one_die_held_across_combat_end() {
        use crate::action_pipeline::apply_legal_action;
        use crate::end_turn;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::mana;
        use crate::undo::UndoStack;
        use mk_types::ids::{ModifierId, SkillId};
        use mk_types::modifier::*;

        const DIE_0: &str = "die_0";
        const DIE_1: &str = "die_1";
        const DIE_2: &str = "die_2";
        const DIE_3: &str = "die_3";
        const DIE_4: &str = "die_4";
        const MOD_BLOCKED: &str = "p1_who_needs_magic";

        // Test both city conquest and failed assault withdrawal (Rules 6b, 7a, 8).
        for conquer_city in [true, false] {
            let city_pos = HexCoord::new(2, 0);
            // 3P game with turn_order [p0, p2, p1] so p0's EndTurn advances to p2 without
            // triggering p1's flipped-token skip, proving p0's EndTurn never releases p1's die.
            let mut state = setup_coop_game_with_heroes(
                city_pos,
                2,
                &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            );
            place_players_adjacent(&mut state, city_pos);
            let p0_id = state.players[0].id.clone();
            let p1_id = state.players[1].id.clone();
            let p2_id = state.players[2].id.clone();
            let p0_origin = state.players[0].position;
            state.turn_order = vec![p0_id.clone(), p2_id, p1_id.clone()];
            state.current_player_index = 0;
            state.time_of_day = TimeOfDay::Day;
            state.source.dice = make_source_dice(&[
                (DIE_0, ManaColor::Red, false),
                (DIE_1, ManaColor::Blue, false),
                (DIE_2, ManaColor::Green, false),
                (DIE_3, ManaColor::White, false),
                (DIE_4, ManaColor::Gold, false),
            ]);

            apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
            apply_respond(&mut state, 1, true).unwrap();

            assert_eq!(mana::source_dice_remaining(&state, 0, false), 1);
            assert_eq!(mana::source_dice_remaining(&state, 1, false), 1);

            // SourceBlocked (e.g., Who Needs Magic) blocks invitee's shared die without affecting initiator.
            {
                let mut blocked = state.clone();
                blocked.active_modifiers.push(ActiveModifier {
                    id: ModifierId::from(MOD_BLOCKED),
                    source: ModifierSource::Skill {
                        skill_id: SkillId::from(SKILL_TOVAK_WHO_NEEDS_MAGIC),
                        player_id: p1_id.clone(),
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::SourceBlocked,
                    },
                    created_at_round: blocked.round,
                    created_by_player_id: p1_id.clone(),
                });
                assert_eq!(mana::source_dice_remaining(&blocked, 1, false), 0);
                assert!(!mana::spend_source_die(&mut blocked, 1, DIE_1, false));
                assert_eq!(mana::source_dice_remaining(&blocked, 0, false), 1);
            }

            // Initiator spends DIE_0; cannot spend a second die; invitee cannot see or spend DIE_0.
            assert!(mana::spend_source_die(&mut state, 0, DIE_0, false));
            assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));
            assert!(!mana::is_in_source(&state, find_die(&state, DIE_0)));
            assert_eq!(mana::source_dice_remaining(&state, 0, false), 0);
            assert!(!mana::spend_source_die(&mut state, 0, DIE_2, false));
            assert!(
                !mana::spendable_source_dice(&state, 1, 1).any(|d| d.id.as_str() == DIE_0),
                "Invitee must not see initiator's held die as spendable"
            );
            assert!(!mana::spend_source_die(&mut state, 1, DIE_0, false));

            // Invitee spends DIE_1; cannot spend a second die.
            assert!(mana::spend_source_die(&mut state, 1, DIE_1, false));
            assert_eq!(find_die(&state, DIE_1).taken_by_player_id.as_ref(), Some(&p1_id));
            assert!(!mana::is_in_source(&state, find_die(&state, DIE_1)));
            assert_eq!(mana::source_dice_remaining(&state, 1, false), 0);
            assert!(!mana::spend_source_die(&mut state, 1, DIE_2, false));

            // Finish combat (either conquered or withdrawn) via pipeline EndCombatPhase.
            {
                let combat = state.combat.as_mut().unwrap();
                combat.phase = CombatPhase::Attack;
                for enemy in &mut combat.enemies {
                    enemy.is_defeated = conquer_city;
                }
            }
            let mut undo = UndoStack::new();
            let legal_end = enumerate_legal_actions(&state, 0);
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::EndCombatPhase,
                legal_end.epoch,
            )
            .unwrap();

            assert!(state.combat.is_none());
            let city_conquered = state
                .map
                .hexes
                .get(&city_pos.key())
                .and_then(|h| h.site.as_ref())
                .is_some_and(|s| s.is_conquered);
            assert_eq!(city_conquered, conquer_city);
            if !conquer_city {
                assert_eq!(state.players[0].position, p0_origin);
            }

            // Both dice remain held across combat_end on both conquest and withdrawal.
            assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));
            assert_eq!(find_die(&state, DIE_1).taken_by_player_id.as_ref(), Some(&p1_id));
            assert!(!mana::is_in_source(&state, find_die(&state, DIE_0)));
            assert!(!mana::is_in_source(&state, find_die(&state, DIE_1)));
            assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_0)]);
            assert_eq!(state.players[1].used_die_ids, vec![SourceDieId::from(DIE_1)]);

            // Initiator finishes EndTurn -> DIE_0 returns & rerolls, while DIE_1 remains held by invitee.
            let legal_turn = enumerate_legal_actions(&state, 0);
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::EndTurn,
                legal_turn.epoch,
            )
            .unwrap();
            assert!(find_die(&state, DIE_0).taken_by_player_id.is_none());
            assert!(mana::is_in_source(&state, find_die(&state, DIE_0)));
            assert_eq!(
                find_die(&state, DIE_1).taken_by_player_id.as_ref(),
                Some(&p1_id),
                "Initiator's EndTurn must not release invitee's held die (conquer={conquer_city})"
            );

            // Invitee completes EndTurn -> DIE_1 returns & clears taken_by_player_id.
            state.players[1]
                .flags
                .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
            end_turn::end_turn(&mut state, 1).unwrap();
            assert!(find_die(&state, DIE_1).taken_by_player_id.is_none());
            assert!(mana::is_in_source(&state, find_die(&state, DIE_1)));
            assert!(state.players[1].used_die_ids.is_empty());
        }
    }

    #[test]
    fn coop_mana_storm_depletes_source_for_later_participant() {
        use crate::card_play::{play_card, CardPlayError};
        use crate::mana;
        use crate::modifiers::is_rule_active;
        use mk_types::modifier::RuleOverride;

        const DIE_0: &str = "die_0";
        const DIE_1: &str = "die_1";
        const DIE_2: &str = "die_2";
        const DIE_3: &str = "die_3";
        const DIE_4: &str = "die_4";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        state.source.dice = make_source_dice(&[
            (DIE_0, ManaColor::Red, false),
            (DIE_1, ManaColor::Blue, false),
            (DIE_2, ManaColor::Green, false),
            (DIE_3, ManaColor::White, false),
            (DIE_4, ManaColor::Black, true),
        ]);

        apply_propose(&mut state, 0, city_pos, &[1, 2], &[(0, 1), (1, 1), (2, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        apply_respond(&mut state, 2, true).unwrap();

        // Participant 0 holds DIE_0 (Red).
        assert!(mana::spend_source_die(&mut state, 0, DIE_0, false));
        assert_eq!(find_die(&state, DIE_0).color, ManaColor::Red);

        // Participant 1 casts Mana Storm powered using a White token (not a Source die).
        state.players[1].hand = vec![CardId::from(CARD_MANA_STORM)];
        state.players[1].crystals = Crystals::default();
        state.players[1].pure_mana = vec![ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        state.rng = mk_types::rng::RngState::new(27);
        play_card(&mut state, 1, 0, true, None).unwrap();
        resolve_mana_source_choice_if_pending(&mut state, 1, is_token_payment);

        // Only the 4 in-Source dice were rerolled; Participant 0's held DIE_0 was untouched,
        // and each rerolled die updated both face color and Day depletion state.
        assert_eq!(
            state.rng,
            mk_types::rng::RngState {
                seed: 27,
                counter: 4,
            },
            "Mana Storm powered must reroll only the 4 in-Source dice, skipping DIE_0"
        );
        assert_eq!(find_die(&state, DIE_0).color, ManaColor::Red);
        assert!(!find_die(&state, DIE_0).is_depleted);
        assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));

        for (die_id, expected_color, expected_depleted) in [
            (DIE_1, ManaColor::Green, false),
            (DIE_2, ManaColor::Blue, false),
            (DIE_3, ManaColor::Black, true),
            (DIE_4, ManaColor::Gold, false),
        ] {
            let die = find_die(&state, die_id);
            assert_eq!(die.color, expected_color, "{die_id} should reroll to {expected_color:?}");
            assert_eq!(
                die.is_depleted, expected_depleted,
                "{die_id} Day depletion should match rerolled face"
            );
            assert!(die.taken_by_player_id.is_none());
        }

        // 3x ExtraSourceDie + BlackAsAnyColor + GoldAsAnyColor are SelfScope to Participant 1 only.
        assert_eq!(mana::source_dice_allowance(&state, 1, false), 4);
        assert!(is_rule_active(&state, 1, RuleOverride::BlackAsAnyColor));
        assert!(is_rule_active(&state, 1, RuleOverride::GoldAsAnyColor));
        assert_eq!(mana::source_dice_allowance(&state, 2, false), 1);
        assert!(!is_rule_active(&state, 2, RuleOverride::BlackAsAnyColor));
        assert!(!is_rule_active(&state, 2, RuleOverride::GoldAsAnyColor));

        // Participant 1 spends all 4 remaining Source dice (1 base + 3 ExtraSourceDie).
        for die_id in [DIE_1, DIE_2, DIE_3, DIE_4] {
            assert!(
                mana::spend_source_die(&mut state, 1, die_id, false),
                "Participant 1 should be able to spend {die_id} with Mana Storm powered allowance"
            );
            assert_eq!(find_die(&state, die_id).taken_by_player_id.as_ref(), Some(&p1_id));
        }
        assert_eq!(mana::source_dice_remaining(&state, 1, false), 0);

        // FAQ S14: Participant 2 still has a 1-die budget, but 0 shared dice remain in Source.
        assert_eq!(mana::source_dice_remaining(&state, 2, false), 1);
        assert_eq!(mana::spendable_source_dice(&state, 2, 1).count(), 0);
        state.players[2].hand = vec![CardId::from(CARD_SWIFTNESS)];
        state.players[2].pure_mana.clear();
        state.players[2].crystals = Crystals::default();
        assert_eq!(
            play_card(&mut state, 2, 0, true, None).unwrap_err(),
            CardPlayError::ManaSourceRequired
        );
    }

    #[test]
    fn coop_mana_steal_and_mana_draw_preserve_ownership() {
        use crate::card_play::play_card;
        use crate::effect_queue;
        use crate::end_turn;
        use crate::mana;
        use mk_types::pending::{ActivePending, ChoiceResolution};

        const DIE_0: &str = "die_0";
        const DIE_1: &str = "die_1";
        const DIE_2: &str = "die_2";
        const DIE_3: &str = "die_3";
        const DIE_4: &str = "die_4";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;

        let p0_id = state.players[0].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p0_id.clone(), state.players[1].id.clone(), p2_id.clone()];
        state.current_player_index = 0;

        state.source.dice = make_source_dice(&[
            (DIE_0, ManaColor::Red, false),
            (DIE_1, ManaColor::Blue, false),
            (DIE_2, ManaColor::White, false),
            (DIE_3, ManaColor::Green, false),
            (DIE_4, ManaColor::Gold, false),
        ]);

        // Participant 2 reserves DIE_2 via Mana Steal before the assault.
        state.source.dice[2].taken_by_player_id = Some(p2_id.clone());
        state.players[2].tactic_state.stored_mana_die = Some(StoredManaDie {
            die_id: SourceDieId::from(DIE_2),
            color: ManaColor::White,
        });
        state.players[2].tactic_state.mana_steal_used_this_turn = false;

        apply_propose(&mut state, 0, city_pos, &[1, 2], &[(0, 1), (1, 1), (2, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        apply_respond(&mut state, 2, true).unwrap();

        // Participant 0 plays Mana Draw powered (using a White token), takes DIE_0 and sets it to Blue.
        state.players[0].hand = vec![CardId::from(CARD_MANA_DRAW)];
        state.players[0].crystals = Crystals::default();
        state.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        play_card(&mut state, 0, 0, true, None).unwrap();
        resolve_mana_source_choice_if_pending(&mut state, 0, is_token_payment);

        let die_0_choice_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => match &choice.resolution {
                ChoiceResolution::ManaDrawDieSelect { die_ids, .. } => {
                    assert!(
                        !die_ids.iter().any(|id| id.as_str() == DIE_2),
                        "Mana Draw must not offer Participant 2's Mana Steal die"
                    );
                    die_ids
                        .iter()
                        .position(|id| id.as_str() == DIE_0)
                        .expect("DIE_0 should be offered to Mana Draw")
                }
                other => panic!("Expected ManaDrawDieSelect, got {:?}", other),
            },
            other => panic!("Expected pending Choice, got {:?}", other),
        };
        effect_queue::resolve_pending_choice(&mut state, 0, die_0_choice_idx).unwrap();

        let blue_choice_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => choice
                .options
                .iter()
                .position(|opt| {
                    matches!(
                        opt,
                        mk_types::effect::CardEffect::GainMana {
                            color: ManaColor::Blue,
                            ..
                        }
                    )
                })
                .expect("Blue option should exist for Mana Draw"),
            other => panic!("Expected ManaDrawTakeDie choice, got {:?}", other),
        };
        effect_queue::resolve_pending_choice(&mut state, 0, blue_choice_idx).unwrap();

        assert_eq!(find_die(&state, DIE_0).color, ManaColor::Blue);
        assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));
        assert_eq!(state.players[0].mana_draw_die_ids, vec![SourceDieId::from(DIE_0)]);
        assert!(!mana::is_in_source(&state, find_die(&state, DIE_0)));

        // Participant 1 casts Mana Storm powered and consumes all remaining in-Source dice.
        state.players[1].hand = vec![CardId::from(CARD_MANA_STORM)];
        state.players[1].crystals = Crystals::default();
        state.players[1].pure_mana = vec![ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        play_card(&mut state, 1, 0, true, None).unwrap();
        resolve_mana_source_choice_if_pending(&mut state, 1, is_token_payment);

        // Neither DIE_0 (Mana Draw) nor DIE_2 (Mana Steal) was rerolled or stolen by Mana Storm.
        assert_eq!(find_die(&state, DIE_0).color, ManaColor::Blue);
        assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));
        assert_eq!(find_die(&state, DIE_2).color, ManaColor::White);
        assert_eq!(find_die(&state, DIE_2).taken_by_player_id.as_ref(), Some(&p2_id));

        for die_id in [DIE_1, DIE_3, DIE_4] {
            assert!(mana::spend_source_die(&mut state, 1, die_id, false));
        }
        assert!(!mana::spend_source_die(&mut state, 1, DIE_0, false));
        assert!(!mana::spend_source_die(&mut state, 1, DIE_2, false));
        assert_eq!(
            state
                .source
                .dice
                .iter()
                .filter(|d| mana::is_in_source(&state, d))
                .count(),
            0
        );

        // Even with 0 shared Source dice remaining, Participant 2's private Mana Steal die is spendable.
        let p2_spendable: Vec<&str> = mana::spendable_source_dice(&state, 2, 1)
            .map(|d| d.id.as_str())
            .collect();
        assert_eq!(p2_spendable, vec![DIE_2]);

        // Branch A: If Participant 2 does NOT spend their Mana Steal die, EndTurn preserves it.
        {
            let mut unused = state.clone();
            unused.combat = None;
            unused.players[2]
                .flags
                .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
            end_turn::end_turn(&mut unused, 2).unwrap();
            assert!(unused.players[2].tactic_state.stored_mana_die.is_some());
            assert_eq!(find_die(&unused, DIE_2).taken_by_player_id.as_ref(), Some(&p2_id));
            assert_eq!(find_die(&unused, DIE_2).color, ManaColor::White);
        }

        // Branch B: Spending Mana Steal powers Swiftness without consuming Participant 2's 1 free shared die.
        state.players[2].hand = vec![CardId::from(CARD_SWIFTNESS)];
        state.players[2].pure_mana.clear();
        state.players[2].crystals = Crystals::default();
        play_card(&mut state, 2, 0, true, None).unwrap();
        assert!(state.players[2].tactic_state.mana_steal_used_this_turn);
        assert_eq!(
            mana::source_dice_remaining(&state, 2, false),
            1,
            "Spending private Mana Steal die must not consume Participant 2's free shared Source die"
        );

        // When Participant 2 ends turn after spending Mana Steal, DIE_2 returns to Source and clears stored_mana_die.
        state.combat = None;
        state.players[2]
            .flags
            .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        end_turn::end_turn(&mut state, 2).unwrap();
        assert!(state.players[2].tactic_state.stored_mana_die.is_none());
        assert!(find_die(&state, DIE_2).taken_by_player_id.is_none());
        assert!(mana::is_in_source(&state, find_die(&state, DIE_2)));

        // When Participant 0 ends turn, DIE_0 (Mana Draw) returns unrerolled with Blue preserved.
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        end_turn::end_turn(&mut state, 0).unwrap();
        assert_eq!(find_die(&state, DIE_0).color, ManaColor::Blue);
        assert!(find_die(&state, DIE_0).taken_by_player_id.is_none());
        assert!(mana::is_in_source(&state, find_die(&state, DIE_0)));
    }

    #[test]
    fn coop_source_opening_return_preserved_when_owner_ends_turn_before_returner() {
        use crate::action_pipeline::apply_legal_action;
        use crate::end_turn::{self, EndTurnResult};
        use crate::legal_actions::enumerate_legal_actions;
        use crate::mana;
        use crate::undo::UndoStack;
        use mk_types::ids::SkillId;
        use mk_types::pending::ActivePending;

        const DIE_0: &str = "die_0";
        const DIE_1: &str = "die_1";
        const DIE_2: &str = "die_2";
        const DIE_3: &str = "die_3";
        const DIE_4: &str = "die_4";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            2,
            &[Hero::Goldyx, Hero::Tovak, Hero::Arythea],
        );
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        // Order [p0, p2, p1] lets p0 run a full EndTurn advancing to p2 before p1 settles Step 8.
        state.turn_order = vec![p0_id.clone(), p2_id, p1_id.clone()];
        state.current_player_index = 0;

        state.players[0]
            .skills
            .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
        state.source.dice = make_source_dice(&[
            (DIE_0, ManaColor::Green, false),
            (DIE_1, ManaColor::Blue, false),
            (DIE_2, ManaColor::Red, false),
            (DIE_3, ManaColor::White, false),
            (DIE_4, ManaColor::Gold, false),
        ]);

        // Goldyx activates Source Opening (skip reroll -> placed in center).
        let mut undo = UndoStack::new();
        let legal_skill = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
            },
            legal_skill.epoch,
        )
        .unwrap();
        let legal_skip = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            legal_skip.epoch,
        )
        .unwrap();
        assert_eq!(state.interactive_skill_center.len(), 1);

        // Enter 2-participant cooperative assault between Goldyx (p0) and Tovak (p1).
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Tovak returns Goldyx's Source Opening during the assault and spends 2 dice (DIE_2 + extra DIE_1).
        let legal_return = enumerate_legal_actions(&state, 1);
        assert!(legal_return.actions.contains(&LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        }));
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
            },
            legal_return.epoch,
        )
        .unwrap();
        assert_eq!(state.pending_source_opening_returns.len(), 1);
        assert_eq!(mana::source_dice_allowance(&state, 1, true), 2);

        assert!(mana::spend_source_die(&mut state, 0, DIE_0, false));
        assert!(mana::spend_source_die(&mut state, 1, DIE_2, false));
        assert!(mana::spend_source_die(&mut state, 1, DIE_1, true));

        // End combat cleanly via pipeline.
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            for enemy in &mut combat.enemies {
                enemy.is_defeated = true;
            }
        }
        let legal_end_combat = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            legal_end_combat.epoch,
        )
        .unwrap();

        // Owner (Goldyx) ends turn FIRST -> must NOT wipe Tovak's ReturnedSourceOpening,
        // ExtraSourceDie, or held dice.
        let blue_before = state.players[0].crystals.blue;
        let legal_end_turn = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndTurn,
            legal_end_turn.epoch,
        )
        .unwrap();

        assert_eq!(state.current_player_index, 1);
        assert!(find_die(&state, DIE_0).taken_by_player_id.is_none());
        assert_eq!(
            state.pending_source_opening_returns.len(),
            1,
            "Owner ending turn first must preserve co-participant's ReturnedSourceOpening"
        );
        assert_eq!(mana::source_dice_allowance(&state, 1, true), 2);
        assert_eq!(find_die(&state, DIE_1).taken_by_player_id.as_ref(), Some(&p1_id));
        assert_eq!(find_die(&state, DIE_2).taken_by_player_id.as_ref(), Some(&p1_id));

        // Co-participant (Tovak) now settles EndTurn -> Goldyx gains 1 Blue crystal and
        // Tovak receives SourceOpeningReroll for DIE_1.
        state.players[1]
            .flags
            .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        let res = end_turn::end_turn(&mut state, 1).unwrap();
        assert!(matches!(res, EndTurnResult::AwaitingEndTurnChoice));
        assert_eq!(state.players[0].crystals.blue, blue_before + 1);
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::SourceOpeningReroll { ref die_id }) if die_id.as_str() == DIE_1
        ));
        assert!(state.pending_source_opening_returns.is_empty());

        // Resolve reroll choice (keep color) -> DIE_1 keeps Blue and both Tovak's dice return.
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveSourceOpeningReroll { reroll: false },
            epoch,
        )
        .unwrap();
        assert_eq!(find_die(&state, DIE_1).color, ManaColor::Blue);
        assert!(find_die(&state, DIE_1).taken_by_player_id.is_none());
        assert!(find_die(&state, DIE_2).taken_by_player_id.is_none());
    }
}
