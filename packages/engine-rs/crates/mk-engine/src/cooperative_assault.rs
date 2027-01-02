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

use crate::action_result::ApplyError;
use crate::combat;
use crate::undo::UndoStack;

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

    // Validate the target hex: an unconquered city, or an active Faction Leader's space
    let (target, garrison_size) = resolve_cooperative_target(state, hex_coord)?;

    // Validate proposer is adjacent
    let proposer_pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: proposer has no position".into()))?;
    if !crate::movement::is_adjacent_to_city_or_megapolis(state, proposer_pos, hex_coord) {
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

    // Validate end of round not announced and scenario end not triggered (rulebook §2a)
    if state.end_of_round_announced_by.is_some() {
        return Err(ApplyError::InternalError(
            "CoopAssault: end of round announced".into(),
        ));
    }
    if state.scenario_end_triggered {
        return Err(ApplyError::InternalError(
            "CoopAssault: scenario end triggered".into(),
        ));
    }

    // Validate invitees
    for &inv_idx in invited_player_idxs {
        validate_invitee(state, inv_idx, hex_coord)?;
    }

    // Validate distribution
    validate_distribution(
        player_idx,
        invited_player_idxs,
        distribution,
        garrison_size,
        target,
    )?;

    state.pending_cooperative_assault = Some(CooperativeAssaultProposal {
        target,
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
/// 1. Flip Round Order tokens for invitees only (FAQ S17)
/// 2. Draw face-down city defenders if the city hex is still unpopulated
/// 3. Shuffle garrison enemy tokens via RNG
/// 4. Order participants in cyclic Round Order starting with the proposer (FAQ S15)
/// 5. Slice shuffled tokens into per-participant assignments and enter Pre-Move window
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

    // 2. Ensure city defenders exist (drawn face-down when an explored city has none yet)
    let (city_color, secondary_city_color, needs_city_draw) = {
        let hex_state = state
            .map
            .hexes
            .get(&hex_key)
            .ok_or_else(|| ApplyError::InternalError("CoopAssault: city hex not found".into()))?;
        let (c0, c1) = if proposal.target == CooperativeAssaultTarget::City {
            crate::movement::city_colors_at(state, proposal.hex_coord)
        } else {
            (None, None)
        };
        (c0, c1, hex_state.enemies.is_empty())
    };
    if needs_city_draw && proposal.target == CooperativeAssaultTarget::City {
        let city_level = crate::movement::city_level_at(state, proposal.hex_coord);
        crate::movement::draw_city_defenders_for_colors(
            state,
            proposal.hex_coord,
            city_color,
            secondary_city_color,
            city_level,
        );
    }

    // 3. Collect garrison enemy tokens and shuffle via RNG
    let mut enemy_tokens: Vec<EnemyTokenId> = state
        .map
        .hexes
        .get(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: city hex not found".into()))?
        .enemies
        .iter()
        .map(|e| e.token_id.clone())
        .collect();
    state.rng.shuffle(&mut enemy_tokens);

    // 4. Order participants in cyclic Round Order starting with proposer (FAQ S15)
    let dist_by_idx: BTreeMap<usize, u32> = proposal.distribution.iter().copied().collect();
    let proposer_id = state.players[proposal.proposer_idx].id.clone();
    let start_turn_idx = state
        .turn_order
        .iter()
        .position(|id| *id == proposer_id)
        .unwrap_or(state.current_player_index as usize);

    let ordered_participant_idxs: Vec<usize> = round_order_participants(state, start_turn_idx, |id| {
        state
            .players
            .iter()
            .position(|p| p.id == *id)
            .is_some_and(|idx| dist_by_idx.contains_key(&idx))
    })
    .collect();

    // 5. Slice shuffled tokens into each participant's assigned garrison subset
    let mut token_cursor = 0usize;
    let mut participants = Vec::with_capacity(ordered_participant_idxs.len());
    for p_idx in ordered_participant_idxs {
        let count = dist_by_idx.get(&p_idx).copied().unwrap_or(0) as usize;
        let end = (token_cursor + count).min(enemy_tokens.len());
        let assigned_garrison_tokens = enemy_tokens[token_cursor..end].to_vec();
        token_cursor = end;
        let player = &state.players[p_idx];
        let assault_origin = player.position.ok_or_else(|| {
            ApplyError::InternalError("CoopAssault: participant has no position".into())
        })?;
        participants.push(CooperativeAssaultParticipant {
            player_id: player.id.clone(),
            player_idx: p_idx,
            assault_origin,
            assigned_garrison_tokens,
            challenged_rampaging_hexes: Vec::new(),
            defeated_garrison_tokens: Vec::new(),
            entered: false,
            completed: false,
        });
    }

    // Install sequential cooperative assault state; leave state.combat = None for Pre-Move window.
    state.cooperative_assault = Some(CooperativeAssaultState {
        target: proposal.target,
        proposer_idx: proposal.proposer_idx,
        city_coord: proposal.hex_coord,
        city_color,
        secondary_city_color,
        participants,
        active_participant_idx: 0,
    });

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

/// Which Megapolis hex a cooperative participant enters from `assault_origin`.
/// Returns the partner (`right_coord`) only when adjacent to `right_coord` and not `left_coord`.
pub(crate) fn entry_coord_for_participant(
    state: &GameState,
    city_coord: HexCoord,
    assault_origin: HexCoord,
) -> HexCoord {
    match crate::movement::megapolis_hexes(state, city_coord) {
        Some((left, right))
            if assault_origin.distance(right) == 1 && assault_origin.distance(left) != 1 =>
        {
            right
        }
        _ => city_coord,
    }
}

/// Check if a player is adjacent to a hex.
pub(crate) fn is_adjacent(player_pos: HexCoord, target: HexCoord) -> bool {
    player_pos.neighbors().contains(&target)
}

/// Effective garrison size for a city hex, falling back to the scaled city garrison table
/// when an explored city has not yet had its defenders drawn.
pub(crate) fn city_garrison_size(state: &GameState, hex_coord: HexCoord, hex_state: &HexState) -> u32 {
    if !hex_state.enemies.is_empty() {
        return hex_state.enemies.len() as u32;
    }
    let (Some(city_color), secondary_color) = crate::movement::city_colors_at(state, hex_coord)
    else {
        return 0;
    };
    let city_level = crate::movement::city_level_at(state, hex_coord);
    match secondary_color {
        Some(secondary) => {
            (mk_data::city_garrison::get_scaled_city_garrison(city_color, city_level.div_ceil(2))
                .len()
                + mk_data::city_garrison::get_scaled_city_garrison(secondary, city_level / 2).len())
                as u32
        }
        None => mk_data::city_garrison::get_scaled_city_garrison(city_color, city_level).len() as u32,
    }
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

    if !state.scenario_config.cities_can_be_entered || state.scenario_config.destroyed_cities {
        return Err(ApplyError::InternalError(
            "CoopAssault: city entry is blocked by scenario".into(),
        ));
    }

    if site.is_conquered {
        return Err(ApplyError::InternalError(
            "CoopAssault: city already conquered".into(),
        ));
    }

    if crate::movement::city_anchor_coord(state, hex_coord) != hex_coord {
        return Err(ApplyError::InternalError(
            "CoopAssault: must target city anchor hex".into(),
        ));
    }

    let enemy_count = city_garrison_size(state, hex_coord, hex_state);
    if enemy_count == 0 {
        return Err(ApplyError::InternalError(
            "CoopAssault: city has no garrison enemies".into(),
        ));
    }

    Ok(enemy_count)
}

/// The active (not defeated, level above 0) Faction Leader standing on `hex_coord`.
pub fn active_faction_leader_at(state: &GameState, hex_coord: HexCoord) -> Option<&FactionLeaderState> {
    state
        .faction_leaders
        .values()
        .find(|l| !l.defeated && l.current_level > 0 && l.position == Some(hex_coord))
}

/// Resolve what a cooperative assault on `hex_coord` targets and how many accompanying
/// or garrison tokens it must distribute. An unconquered city keeps the city rules;
/// otherwise an active Faction Leader's space is a leader assault whose accompanying
/// tokens are the enemies on the hex. Graveyards and other adventure sites are never targets.
pub(crate) fn resolve_cooperative_target(
    state: &GameState,
    hex_coord: HexCoord,
) -> Result<(CooperativeAssaultTarget, u32), ApplyError> {
    let hex_state = state
        .map
        .hexes
        .get(&hex_coord.key())
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: hex not found".into()))?;
    // An unconquered city keeps its own rules (including scenario entry restrictions).
    if hex_state
        .site
        .as_ref()
        .is_some_and(|s| s.site_type == SiteType::City && !s.is_conquered)
    {
        return get_garrison_size(state, hex_coord)
            .map(|size| (CooperativeAssaultTarget::City, size));
    }
    // Graveyards and other adventure sites are entered by a single player only.
    if crate::movement::get_effective_site_type(state, hex_coord)
        .is_some_and(|t| t == SiteType::Graveyard || mk_data::sites::is_adventure_site(t))
    {
        return Err(ApplyError::InternalError(
            "CoopAssault: adventure sites cannot be assaulted cooperatively".into(),
        ));
    }
    if let Some(leader) = active_faction_leader_at(state, hex_coord) {
        return Ok((
            CooperativeAssaultTarget::FactionLeader {
                faction: leader.faction,
            },
            hex_state.enemies.len() as u32,
        ));
    }
    // Preserve the city-specific error for non-leader hexes.
    get_garrison_size(state, hex_coord).map(|size| (CooperativeAssaultTarget::City, size))
}

/// Minimum tokens each participant must receive. Cities require at least one each. A
/// leader assault asks the same, but when the hex holds fewer tokens than participants
/// everyone still fights the leader, so shares may be empty.
pub(crate) fn distribution_min_share(
    target: CooperativeAssaultTarget,
    participant_count: usize,
    token_count: u32,
) -> u32 {
    match target {
        CooperativeAssaultTarget::City => 1,
        CooperativeAssaultTarget::FactionLeader { .. } => {
            u32::from(token_count as usize >= participant_count)
        }
    }
}

/// Move cost for the active participant to enter the target hex: the fixed `2` for a
/// city (FAQ S10), the hex's effective cost (overlay-aware) for a Faction Leader.
/// `u32::MAX` when the hex cannot be entered.
pub(crate) fn entry_move_cost(
    state: &GameState,
    player_idx: usize,
    coop: &CooperativeAssaultState,
) -> u32 {
    match coop.target {
        CooperativeAssaultTarget::City => 2,
        CooperativeAssaultTarget::FactionLeader { .. } => coop
            .participants
            .get(coop.active_participant_idx)
            .and_then(|p| {
                // Same step cost as ordinary movement, including wall surcharges.
                crate::movement::evaluate_move_step(
                    state,
                    player_idx,
                    p.assault_origin,
                    coop.city_coord,
                )
                .cost
            })
            .unwrap_or(u32::MAX),
    }
}

/// Whether the target is assaulted as a fortified site (city, or a fortified site
/// under the leader). Fortified assaults cost `-1` Reputation and withdraw on failure.
fn target_is_fortified(state: &GameState, coop: &CooperativeAssaultState) -> bool {
    match coop.target {
        CooperativeAssaultTarget::City => true,
        CooperativeAssaultTarget::FactionLeader { .. } => {
            crate::movement::get_effective_site_type(state, coop.city_coord)
                .is_some_and(mk_data::sites::is_fortified)
        }
    }
}

/// Validate an invitee for a cooperative assault.
pub(crate) fn validate_invitee(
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
    if !crate::movement::is_adjacent_to_city_or_megapolis(state, inv_pos, city_hex) {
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
    target: CooperativeAssaultTarget,
) -> Result<(), ApplyError> {
    // All participants must appear exactly once
    let mut all_participants = vec![proposer_idx];
    all_participants.extend_from_slice(invited_player_idxs);

    if distribution.len() != all_participants.len() {
        return Err(ApplyError::InternalError(
            "CoopAssault: distribution size mismatch".into(),
        ));
    }

    let min_share = distribution_min_share(target, all_participants.len(), garrison_size);
    let mut total_count = 0u32;
    for &(p_idx, count) in distribution {
        if !all_participants.contains(&p_idx) {
            return Err(ApplyError::InternalError(
                "CoopAssault: distribution contains unknown participant".into(),
            ));
        }
        if count < min_share {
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

        if !crate::movement::is_adjacent_to_city_or_megapolis(state, pos, city_hex) {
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

/// Generate all valid distributions for `target` (see `distribution_min_share`).
pub fn generate_distributions(
    target: CooperativeAssaultTarget,
    initiator_idx: usize,
    invitees: &[usize],
    garrison_size: u32,
) -> Vec<Vec<(usize, u32)>> {
    let mut all_participants = vec![initiator_idx];
    all_participants.extend_from_slice(invitees);
    let n = all_participants.len();

    let min_share = distribution_min_share(target, n, garrison_size);
    let reserved = min_share * n as u32;
    if garrison_size < reserved {
        return Vec::new(); // Can't give each participant the minimum share
    }

    let remaining = garrison_size - reserved;
    let mut results = Vec::new();
    let mut counts = vec![min_share; n];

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

/// Yield player indices in cyclic Round Order starting from `start_turn_idx`,
/// filtered by `include(player_id)`.
pub(crate) fn round_order_participants<'a>(
    state: &'a GameState,
    start_turn_idx: usize,
    mut include: impl FnMut(&PlayerId) -> bool + 'a,
) -> impl Iterator<Item = usize> + 'a {
    let start = start_turn_idx.min(state.turn_order.len());
    state
        .turn_order
        .iter()
        .cycle()
        .skip(start)
        .take(state.turn_order.len())
        .filter(move |id| include(id))
        .filter_map(|id| state.players.iter().position(|player| player.id == *id))
}

/// Return whether `player_idx` is an invited player who has not yet accepted `proposal`.
pub(crate) fn is_pending_cooperative_responder(
    proposal: &CooperativeAssaultProposal,
    player_idx: usize,
) -> bool {
    proposal.invited_player_idxs.contains(&player_idx)
        && !proposal.accepted_player_idxs.contains(&player_idx)
}

/// Return the first invited player index who has not yet accepted a pending
/// cooperative assault proposal during `PlayerTurns`.
pub fn next_cooperative_responder_idx(state: &GameState) -> Option<usize> {
    if state.round_phase != RoundPhase::PlayerTurns {
        return None;
    }
    let proposal = state.pending_cooperative_assault.as_ref()?;
    proposal
        .invited_player_idxs
        .iter()
        .copied()
        .find(|&idx| idx < state.players.len() && is_pending_cooperative_responder(proposal, idx))
}

/// Return the currently active participant's `PlayerId` during sequential
/// cooperative assault (Pre-Move or Combat), or fall back to combat metadata
/// when a test constructs a cooperative `CombatState` directly.
pub fn active_cooperative_participant_id(state: &GameState) -> Option<&PlayerId> {
    if let Some(coop) = state.cooperative_assault.as_ref() {
        let participant = coop.participants.get(coop.active_participant_idx)?;
        if !participant.completed {
            return Some(&participant.player_id);
        }
    }
    let combat = state.combat.as_ref()?;
    let idx = combat.active_cooperative_participant_idx?;
    combat.cooperative_participants.get(idx)
}

/// Return the currently active participant's `player_idx` during sequential
/// cooperative assault (Pre-Move or Combat).
pub fn active_cooperative_participant_idx(state: &GameState) -> Option<usize> {
    let active_id = active_cooperative_participant_id(state)?;
    state.players.iter().position(|player| player.id == *active_id)
}

/// True when `player_idx` is inside an encounter-wide window (Volkare attack,
/// PvP defender combat, sequential cooperative assault Pre-Move/Combat, or
/// cooperative Step 8) that keeps their deferred turn-start tactic pending
/// stashed until control returns.
pub(crate) fn is_turn_start_pending_deferred(state: &GameState, player_idx: usize) -> bool {
    state
        .pending_volkare_attack
        .as_ref()
        .is_some_and(|a| a.target_player_idx == player_idx)
        || state
            .pvp_combat
            .as_ref()
            .is_some_and(|pvp| pvp.defender_idx == player_idx)
        || crate::volkare_coop::volkare_coop_active_player_idx(state) == Some(player_idx)
        || cooperative_end_turn_participant(state) == Some(player_idx)
        || active_cooperative_participant_idx(state) == Some(player_idx)
}

/// True when `player_idx` is the active cooperative assault participant inside
/// their Pre-Move window (`state.cooperative_assault.is_some()` and `state.combat.is_none()`).
pub fn is_in_cooperative_pre_move(state: &GameState, player_idx: usize) -> bool {
    state.combat.is_none()
        && state.cooperative_assault.is_some()
        && active_cooperative_participant_idx(state) == Some(player_idx)
}

/// Record a voluntary rampaging hex challenge during a cooperative participant's
/// Pre-Move window (FAQ S14) without starting combat or revealing city defenders.
pub fn apply_pre_move_challenge_rampaging(
    state: &mut GameState,
    player_idx: usize,
    hex: HexCoord,
) -> Result<(), ApplyError> {
    if !is_in_cooperative_pre_move(state, player_idx) {
        return Err(ApplyError::InternalError(
            "CoopAssault: not in cooperative Pre-Move window".into(),
        ));
    }
    let (city_coord, assault_origin) = {
        let coop = state
            .cooperative_assault
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("CoopAssault: no active assault".into()))?;
        let origin = coop
            .participants
            .get(coop.active_participant_idx)
            .ok_or_else(|| ApplyError::InternalError("CoopAssault: active participant missing".into()))?
            .assault_origin;
        (coop.city_coord, origin)
    };
    let entry_coord = entry_coord_for_participant(state, city_coord, assault_origin);
    if entry_coord.distance(hex) != 1 {
        return Err(ApplyError::InternalError(
            "CoopAssault: challenged rampaging hex is not adjacent to city".into(),
        ));
    }
    if !state.map.hexes.contains_key(&hex.key())
        || !crate::movement::hex_has_active_rampaging(state, hex)
    {
        return Err(ApplyError::InternalError(
            "CoopAssault: hex has no active rampaging enemies".into(),
        ));
    }
    let coop = state
        .cooperative_assault
        .as_mut()
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: no active assault".into()))?;
    let participant = coop
        .participants
        .get_mut(coop.active_participant_idx)
        .ok_or_else(|| ApplyError::InternalError("CoopAssault: active participant missing".into()))?;
    if participant.challenged_rampaging_hexes.contains(&hex) {
        return Err(ApplyError::InternalError(
            "CoopAssault: rampaging hex already challenged".into(),
        ));
    }
    participant.challenged_rampaging_hexes.push(hex);
    Ok(())
}

/// Fixed-cost (2 Move) city entry for the active cooperative assault participant (FAQ S10/S12/S14/S18).
///
/// Moves the participant onto the city, deducts/clears Move, applies `-1` Reputation,
/// reveals ONLY that participant's assigned garrison tokens, collects provoked and
/// challenged rampaging enemies plus adjacent face-up pursuers, and starts their
/// sequential combat phase against only their assigned enemies.
pub fn apply_city_entry(
    state: &mut GameState,
    player_idx: usize,
    target: HexCoord,
    undo_stack: &mut UndoStack,
) -> Result<(), ApplyError> {
    if !is_in_cooperative_pre_move(state, player_idx) {
        return Err(ApplyError::InternalError(
            "CoopAssault: not in cooperative Pre-Move window".into(),
        ));
    }
    let (
        city_coord,
        city_color,
        secondary_city_color,
        active_idx,
        assault_origin,
        assigned_garrison_tokens,
        challenged_rampaging_hexes,
        cooperative_participants,
        player_id,
    ) = {
        let coop = state
            .cooperative_assault
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("CoopAssault: no active assault".into()))?;
        if target != coop.city_coord {
            return Err(ApplyError::InternalError(
                "CoopAssault: must move into target city".into(),
            ));
        }
        let participant = coop
            .participants
            .get(coop.active_participant_idx)
            .ok_or_else(|| {
                ApplyError::InternalError("CoopAssault: active participant missing".into())
            })?;
        if participant.entered {
            return Err(ApplyError::InternalError(
                "CoopAssault: participant already entered city".into(),
            ));
        }
        (
            coop.city_coord,
            coop.city_color,
            coop.secondary_city_color,
            coop.active_participant_idx,
            participant.assault_origin,
            participant.assigned_garrison_tokens.clone(),
            participant.challenged_rampaging_hexes.clone(),
            coop.participants
                .iter()
                .map(|p| p.player_id.clone())
                .collect::<Vec<_>>(),
            participant.player_id.clone(),
        )
    };

    let (entry_cost, fortified, target_kind) = {
        let coop = state
            .cooperative_assault
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("CoopAssault: no active assault".into()))?;
        (
            entry_move_cost(state, player_idx, coop),
            target_is_fortified(state, coop),
            coop.target,
        )
    };
    if state.players[player_idx].move_points < entry_cost {
        return Err(ApplyError::InternalError(format!(
            "CoopAssault: need at least {entry_cost} Move to enter the target"
        )));
    }

    let entry_coord = entry_coord_for_participant(state, city_coord, assault_origin);
    // Collect provoked rampaging hexes from the participant's origin before moving position.
    let mut rampaging_hexes = crate::movement::find_provoked_rampaging_enemies(
        state,
        player_idx,
        assault_origin,
        entry_coord,
    );
    for hex in challenged_rampaging_hexes {
        if !rampaging_hexes.contains(&hex) {
            rampaging_hexes.push(hex);
        }
    }
    rampaging_hexes.retain(|&h| crate::movement::hex_has_active_rampaging(state, h));

    // Build and validate ALL fallible combat inputs BEFORE mutating state or checkpointing.
    // Combat entries: assigned garrison tokens (required) + provoked/challenged rampagers
    // (optional) + adjacent face-up pursuers targeting this participant (optional).
    let mut entries: Vec<combat::CombatEnemyEntry> = assigned_garrison_tokens
        .iter()
        .map(|token| combat::CombatEnemyEntry::map_token(city_coord, token.clone(), true))
        .collect();
    // Every participant faces the Faction Leader at its (frozen) current level.
    if let CooperativeAssaultTarget::FactionLeader { faction } = target_kind {
        entries.extend(
            crate::liberation::leaders_at(state, city_coord).filter(|entry| {
                matches!(entry.origin, CombatEnemyOrigin::FactionLeader { faction: f, .. } if f == faction)
            }),
        );
    }
    for ramp_hex in &rampaging_hexes {
        let walled = crate::movement::has_wall_between(&state.map, entry_coord, *ramp_hex);
        let ramp_entries = crate::movement::collect_rampaging_entries_at_hex(state, *ramp_hex)
            .into_iter()
            .map(move |entry| entry.with_wall_fortified(walled));
        crate::movement::extend_entries_dedup_pursuers(&mut entries, ramp_entries);
    }

    let prepared_pursuit = crate::pursuit::prepare_pursuit_turn(state, player_idx, true)
        .map_err(|e| ApplyError::InternalError(format!("CoopAssault: pursuit snapshot failed: {:?}", e)))?;
    if let Some(ref prep) = prepared_pursuit {
        crate::movement::extend_entries_dedup_pursuers(
            &mut entries,
            prep.snapshot.attacking_entries.iter().cloned(),
        );
    }

    if entries.is_empty() {
        return Err(ApplyError::InternalError(
            "CoopAssault: no enemies for participant city entry".into(),
        ));
    }
    for entry in &entries {
        entry.definition().map_err(|err| {
            ApplyError::InternalError(format!("CoopAssault: enter_combat failed: {err:?}"))
        })?;
    }

    let pursuit_snapshot = prepared_pursuit
        .map(|prepared| crate::pursuit::commit_pursuit_snapshot(state, player_idx, prepared));

    // Apply city entry cost, movement, and -1 Reputation (FAQ S10/S18).
    {
        let player = &mut state.players[player_idx];
        player.move_points = 0;
        player.position = Some(entry_coord);
        player.flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);
        player.units_recruited_this_interaction.clear();
        if fortified {
            crate::effect_queue::change_reputation(player, -1);
        }
    }

    if let Some(coop) = state.cooperative_assault.as_mut() {
        if let Some(participant) = coop.participants.get_mut(active_idx) {
            participant.entered = true;
        }
    }

    // Reveal ONLY this participant's assigned garrison tokens on the city hex (FAQ S14).
    if let Some(city_hex) = state.map.hexes.get_mut(&city_coord.key()) {
        for token_id in &assigned_garrison_tokens {
            if let Some(enemy) = city_hex
                .enemies
                .iter_mut()
                .find(|e| e.token_id == *token_id && !e.is_revealed)
            {
                enemy.is_revealed = true;
            }
        }
    }

    // Revealing defenders is irreversible.
    undo_stack.set_checkpoint();

    let mut assignments: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let instance_ids: Vec<String> = (0..entries.len()).map(|i| format!("enemy_{i}")).collect();
    assignments.insert(player_id.as_str().to_string(), instance_ids);

    let night_mana_rules = matches!(target_kind, CooperativeAssaultTarget::FactionLeader { .. })
        && crate::movement::get_effective_site_type(state, city_coord)
            .is_some_and(mk_data::sites::is_dark_magic_site);
    let is_wall_fortified = crate::movement::has_wall_between(&state.map, assault_origin, entry_coord);
    combat::execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        fortified,
        Some(city_coord),
        combat::EnterCombatOptions {
            night_mana_rules,
            is_wall_fortified,
            assault_origin: Some(assault_origin),
            city_color,
            secondary_city_color,
            combat_context: CombatContext::CooperativeAssault,
            enemy_assignments: Some(assignments),
            cooperative_participants,
            active_cooperative_participant_idx: Some(active_idx),
            ..Default::default()
        },
    )
    .map_err(|e| ApplyError::InternalError(format!("CoopAssault: enter_combat failed: {:?}", e)))?;

    // An earlier participant may already have marked every level: the leader still
    // fights this participant, but there is nothing left for them to attack.
    if let CooperativeAssaultTarget::FactionLeader { faction } = target_kind {
        if state
            .faction_leaders
            .get(&faction)
            .is_some_and(|l| l.remaining_unmarked_levels().is_empty())
        {
            if let Some(combat) = state.combat.as_deref_mut() {
                let ids: Vec<_> = combat
                    .enemies
                    .iter()
                    .filter(|e| e.is_faction_leader())
                    .map(|e| e.instance_id.clone())
                    .collect();
                combat.exhausted_leader_ids.extend(ids);
            }
        }
    }

    if let Some(snap) = pursuit_snapshot {
        let mover_ids = crate::movement::filter_unengaged_pursuer_movers(snap.mover_ids, &entries);
        crate::pursuit::advance_pursuit_movers(
            state,
            player_idx,
            mover_ids,
            false,
            None,
            true,
            snap.unflipped_count,
        );
    }

    Ok(())
}

/// Skip city entry when the active cooperative participant has `< 2` Move and
/// zero other non-Undo actions left (deadlock safeguard).
pub fn skip_unaffordable_entry(
    state: &mut GameState,
    player_idx: usize,
) -> Result<(), ApplyError> {
    if !is_in_cooperative_pre_move(state, player_idx) {
        return Err(ApplyError::InternalError(
            "CoopAssault: not in cooperative Pre-Move window".into(),
        ));
    }
    let can_afford = state
        .cooperative_assault
        .as_ref()
        .is_some_and(|coop| state.players[player_idx].move_points >= entry_move_cost(state, player_idx, coop));
    if can_afford {
        return Err(ApplyError::InternalError(
            "CoopAssault: participant can still afford the entry".into(),
        ));
    }
    let next_player_idx = {
        let coop = state
            .cooperative_assault
            .as_mut()
            .ok_or_else(|| ApplyError::InternalError("CoopAssault: no active assault".into()))?;
        let active_idx = coop.active_participant_idx;
        if let Some(participant) = coop.participants.get_mut(active_idx) {
            participant.completed = true;
        }
        if active_idx + 1 < coop.participants.len() {
            coop.active_participant_idx = active_idx + 1;
            Some(coop.participants[active_idx + 1].player_idx)
        } else {
            None
        }
    };
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    if let Some(next_idx) = next_player_idx {
        begin_invitee_pre_move(state, next_idx);
    } else {
        finalize_cooperative_assault(state, player_idx);
    }
    Ok(())
}

/// Start an invited participant's cooperative assault Pre-Move window with turn-start
/// effects while keeping any deferred turn-start tactic pending stashed behind Sparing Power.
pub(crate) fn begin_invitee_pre_move(state: &mut GameState, next_idx: usize) {
    crate::end_turn::start_player_turn(state, next_idx);
    state.players[next_idx].pending.stash_turn_start_pending();
    crate::end_turn::maybe_offer_sparing_power(state, next_idx);
}

/// Advance or finalize the active sequential cooperative assault after the active
/// participant completes their combat.
///
/// For intermediate participants, records defeated city tokens, marks `completed = true`,
/// advances `active_participant_idx`, and leaves conquest/withdrawal/Step 8 deferred.
/// For the final participant, evaluates conquest, resolves City Leadership (or withdraws
/// all participants who entered), clears `state.cooperative_assault`, and starts Step 8.
pub(crate) fn advance_or_finalize_after_combat(
    state: &mut GameState,
    acting_player_idx: usize,
    defeated_city_tokens: &[EnemyTokenId],
) -> bool {
    let Some(next_player_idx_opt) = state.cooperative_assault.as_mut().map(|coop| {
        let active_idx = coop.active_participant_idx;
        if let Some(participant) = coop.participants.get_mut(active_idx) {
            participant
                .defeated_garrison_tokens
                .extend_from_slice(defeated_city_tokens);
            participant.completed = true;
        }
        if active_idx + 1 < coop.participants.len() {
            coop.active_participant_idx = active_idx + 1;
            Some(coop.participants[active_idx + 1].player_idx)
        } else {
            None
        }
    }) else {
        return false;
    };

    if let Some(next_idx) = next_player_idx_opt {
        begin_invitee_pre_move(state, next_idx);
    } else {
        finalize_cooperative_assault(state, acting_player_idx);
    }
    true
}

/// Finalize a sequential cooperative assault after the last participant finishes
/// (or skips unaffordable entry): evaluate conquest using `city_hex.enemies.is_empty()`,
/// resolve City Leadership or withdraw all entered participants, clear
/// `state.cooperative_assault`, and begin Step 8 in Round Order starting at proposer.
fn finalize_cooperative_assault(state: &mut GameState, acting_player_idx: usize) {
    let Some(coop) = state.cooperative_assault.take() else {
        return;
    };

    // Participants who stay on the target hex instead of withdrawing to their origin.
    let mut staying: Option<usize> = None;
    let mut conquered_city = false;
    match coop.target {
        CooperativeAssaultTarget::City => {
            if let Some(hex) = state.map.hexes.get_mut(&coop.city_coord.key()) {
                let is_city = hex
                    .site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::City);
                if is_city {
                    let was_already_conquered = hex.site.as_ref().is_some_and(|s| s.is_conquered);
                    if !was_already_conquered && hex.enemies.is_empty() {
                        let leader =
                            crate::end_turn::resolve_city_leader(&hex.shield_tokens).cloned();
                        if let Some(ref mut site) = hex.site {
                            site.is_conquered = true;
                            site.owner = leader;
                        }
                        conquered_city = true;
                    }
                }
            }
        }
        CooperativeAssaultTarget::FactionLeader { faction } => {
            // Covers a last participant who skipped entry and never fought.
            crate::action_pipeline::settle_faction_leader(state, faction);
            crate::faction_scenarios::check_faction_leader_scenario_end(state);
            let leader_defeated = state
                .faction_leaders
                .get(&faction)
                .is_some_and(|l| l.defeated);
            if leader_defeated {
                // The initiator keeps the leader's space; everyone else withdraws.
                staying = Some(coop.proposer_idx);
                // A guarded location is liberated (or an ordinary fortified site like a Keep /
                // Mage Tower is conquered) for the initiator once the leader and all guards are gone.
                let key = coop.city_coord.key();
                let hex_clear = state
                    .map
                    .hexes
                    .get(&key)
                    .is_some_and(|h| h.enemies.is_empty())
                    && active_faction_leader_at(state, coop.city_coord).is_none();
                if hex_clear {
                    if let Some(lib_site) = state.map.liberation_sites.get(&key) {
                        if !lib_site.is_liberated && lib_site.pending_spawns.is_empty() {
                            crate::liberation::complete_liberation(
                                state,
                                coop.proposer_idx,
                                coop.city_coord,
                            );
                        }
                    } else {
                        let is_conquerable = state
                            .map
                            .hexes
                            .get(&key)
                            .and_then(|h| h.site.as_ref())
                            .is_some_and(|s| {
                                !s.is_conquered
                                    && (mk_data::sites::is_fortified(s.site_type)
                                        || (s.site_type == SiteType::Mine
                                            && state.scenario_config.mines_require_liberation))
                            });
                        if is_conquerable {
                            crate::action_pipeline::conquer_non_city_site(
                                state,
                                coop.proposer_idx,
                                coop.city_coord,
                            );
                        }
                    }
                }
            }
        }
    }

    if conquered_city {
        crate::action_pipeline::sync_megapolis_conquest_state(state, coop.city_coord);
        crate::action_pipeline::check_city_conquered_scenario_end(state);
    } else {
        // Withdraw every participant who entered back to their individual assault origin.
        // Emit PlayerMoved for earlier participants here; the acting player's move event is
        // synthesized automatically by event_synthesis.rs from pre_position -> post_position.
        for participant in &coop.participants {
            if participant.entered && staying != Some(participant.player_idx) {
                if let Some(player) = state.players.get_mut(participant.player_idx) {
                    let from = player.position;
                    player.position = Some(participant.assault_origin);
                    if participant.player_idx != acting_player_idx {
                        if let Some(from) = from.filter(|&pos| pos != participant.assault_origin) {
                            state.event_buffer.push(
                                mk_types::events::GameEvent::PlayerMoved {
                                    player_id: participant.player_id.clone(),
                                    from,
                                    to: participant.assault_origin,
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    let all_participant_ids: Vec<PlayerId> = coop
        .participants
        .iter()
        .map(|p| p.player_id.clone())
        .collect();
    begin_post_assault_end_turn(state, coop.proposer_idx, &all_participant_ids);
}

/// Start cooperative assault Rulebook Step 8 (post-assault Healing / Special Effects
/// and End-of-Turn sequence) across all assault participants in cyclic Round Order
/// starting with `proposer_idx`.
///
/// Leaves invitees' turn flags untouched until each invitee receives Step 8 control.
pub fn begin_post_assault_end_turn(
    state: &mut GameState,
    proposer_idx: usize,
    participants: &[PlayerId],
) {
    let Some(proposer_id) = state.players.get(proposer_idx).map(|p| p.id.clone()) else {
        return;
    };

    let start_turn_idx = state
        .turn_order
        .iter()
        .position(|id| *id == proposer_id)
        .unwrap_or(state.current_player_index as usize);

    let mut participant_order = Vec::new();
    for idx in round_order_participants(state, start_turn_idx, |id| {
        *id == proposer_id || participants.contains(id)
    }) {
        let pid = state.players[idx].id.clone();
        if !participant_order.contains(&pid) {
            participant_order.push(pid);
        }
    }

    if participant_order.len() <= 1 {
        return;
    }

    state.pending_cooperative_assault_end_turn = Some(CooperativeAssaultEndTurn {
        proposer_idx,
        participant_order,
        completed_participants: Vec::new(),
        proposer_time_bending: false,
        volkare_defense_outcome: None,
    });
}

/// Start post-combat Step 8 for Full-Turn defenders of a Volkare Cooperative Defense (#491).
/// Allows a single Full-Turn defender (`len == 1`) and stores `outcome` so
/// `complete_player_end_turn` resumes from Volkare's turn slot without double-counting
/// final turns.
pub(crate) fn begin_volkare_defense_end_turn(
    state: &mut GameState,
    full_turn_player_ids: &[PlayerId],
    outcome: VolkareCoopOutcome,
) {
    if full_turn_player_ids.is_empty() {
        return;
    }
    let start_turn_idx = (state.current_player_index as usize + 1) % state.turn_order.len().max(1);
    let mut participant_order = Vec::new();
    for idx in round_order_participants(state, start_turn_idx, |id| {
        full_turn_player_ids.contains(id)
    }) {
        let pid = state.players[idx].id.clone();
        if !participant_order.contains(&pid) {
            participant_order.push(pid);
        }
    }
    let Some(first_id) = participant_order.first() else {
        return;
    };
    let Some(first_idx) = state.players.iter().position(|p| p.id == *first_id) else {
        return;
    };
    state.players[first_idx].flags.insert(
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN,
    );
    state.pending_cooperative_assault_end_turn = Some(CooperativeAssaultEndTurn {
        proposer_idx: first_idx,
        participant_order,
        completed_participants: Vec::new(),
        proposer_time_bending: false,
        volkare_defense_outcome: Some(outcome),
    });
}

/// During cooperative assault Step 8, return the `player_idx` of the participant
/// currently taking their post-assault Healing / Special Effects and End-of-Turn window.
pub fn cooperative_end_turn_participant(state: &GameState) -> Option<usize> {
    if state.combat.is_some() {
        return None;
    }
    let step8 = state.pending_cooperative_assault_end_turn.as_ref()?;
    let active_id = step8.participant_order.first()?;
    state.players.iter().position(|player| player.id == *active_id)
}

/// Return `true` when `player_idx` may not gain an extra turn (`The Right Moment`
/// or powered `Space Bending` / Time Bending): either their Round Order token is
/// flipped (they gave up their next turn) or they are a non-proposer participant
/// in cooperative assault Step 8, or they are in Limited Combat.
pub(crate) fn is_extra_turn_forbidden(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    if player
        .flags
        .intersects(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
        || crate::pvp::is_pvp_partial_defender(state, player_idx)
    {
        return true;
    }
    state
        .pending_cooperative_assault_end_turn
        .as_ref()
        .is_some_and(|step8| step8.proposer_idx != player_idx)
}

/// Return `true` when `player_idx` cannot cast powered `Space Bending` (Time Bending):
/// already in a time-bent turn, Round Order token is flipped, or non-proposer in Step 8.
pub(crate) fn is_time_bending_blocked(state: &GameState, player_idx: usize) -> bool {
    state.players[player_idx]
        .flags
        .contains(PlayerFlags::IS_TIME_BENT_TURN)
        || is_extra_turn_forbidden(state, player_idx)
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
        CARD_MARCH, CARD_SHIELD_BASH, CARD_STAMINA, CARD_SWIFTNESS, CARD_SWORD_OF_JUSTICE,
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
    use mk_data::skills::{
        SKILL_GOLDYX_FLIGHT, SKILL_GOLDYX_SOURCE_OPENING, SKILL_TOVAK_WHO_NEEDS_MAGIC,
    };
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
        state.scenario_config.cities_can_be_entered = true;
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
                is_secret: false,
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
    fn destroyed_city_cannot_be_proposed_even_with_enough_defenders() {
        let city = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city, 2);
        place_players_adjacent(&mut state, city);
        let offered = |s: &GameState| {
            crate::legal_actions::enumerate_legal_actions(s, 0).actions.iter().any(
                |a| matches!(a, LegalAction::ProposeCooperativeAssault { hex_coord, .. } if *hex_coord == city),
            )
        };
        assert!(offered(&state));
        state.scenario_config.destroyed_cities = true;
        assert!(!offered(&state));
        let before = serde_json::to_value(&state).unwrap();
        assert!(apply_propose(&mut state, 0, city, &[1], &[(0, 1), (1, 1)]).is_err());
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
    }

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

    /// Helper: enter the target city for the active cooperative assault participant.
    fn enter_coop_city_for_active(state: &mut GameState) {
        let idx = active_cooperative_participant_idx(state).expect("active coop participant");
        let city_coord = state
            .cooperative_assault
            .as_ref()
            .expect("active coop state")
            .city_coord;
        state.players[idx].move_points = state.players[idx].move_points.max(2);
        let mut undo = UndoStack::new();
        apply_city_entry(state, idx, city_coord, &mut undo).unwrap();
    }

    #[test]
    fn accept_single_invitee_triggers_combat() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();

        let result = apply_respond(&mut state, 1, true).unwrap();
        assert!(result, "Should start sequential cooperative assault on full agreement");
        assert!(state.pending_cooperative_assault.is_none());
        assert!(state.cooperative_assault.is_some());
        assert!(state.combat.is_none(), "Pre-Move window starts before city entry");

        enter_coop_city_for_active(&mut state);
        assert!(state.combat.is_some(), "Entering city starts combat for active participant");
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

        let coop = state.cooperative_assault.as_ref().unwrap();
        assert_eq!(coop.participants.len(), 2);
        assert_eq!(coop.participants[0].assigned_garrison_tokens.len(), 1);
        assert_eq!(coop.participants[1].assigned_garrison_tokens.len(), 1);
        assert_ne!(
            coop.participants[0].assigned_garrison_tokens[0],
            coop.participants[1].assigned_garrison_tokens[0]
        );

        enter_coop_city_for_active(&mut state);
        let combat = state.combat.as_ref().unwrap();
        let assignments = combat.enemy_assignments.as_ref().unwrap();
        assert_eq!(assignments.get("player_0").unwrap().len(), 1);
        assert_eq!(assignments.get("player_1"), None);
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
        // Proposer enters city and plays through RangedSiege -> Block -> AssignDamage -> Attack.
        enter_coop_city_for_active(&mut state);
        while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
            let legal = enumerate_legal_actions(&state, 0);
            let action = legal
                .actions
                .iter()
                .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
                .cloned()
                .unwrap_or(LegalAction::EndCombatPhase);
            apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
        }
        assert!(state.players[0].wounds_received_this_turn.hand > 0);
        let proposer_wounds = state.players[0].wounds_received_this_turn.hand;
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
        let legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            legal.epoch,
        )
        .unwrap();

        // After proposer finishes Attack, control hands off to invitee (player 1) in Pre-Move.
        assert!(state.combat.is_none());
        let view = crate::client_state::to_client_state(&state, &state.players[0].id);
        assert_eq!(view.current_player_id, state.players[1].id);
        enter_coop_city_for_active(&mut state);
        while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
            let legal = enumerate_legal_actions(&state, 1);
            let action = legal
                .actions
                .iter()
                .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
                .cloned()
                .unwrap_or(LegalAction::EndCombatPhase);
            apply_legal_action(&mut state, &mut undo, 1, &action, legal.epoch).unwrap();
        }
        assert!(state.players[1].wounds_received_this_turn.hand > 0);
        assert_eq!(
            state.players[0].wounds_received_this_turn.hand,
            proposer_wounds
        );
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
        enter_coop_city_for_active(&mut state);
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

        let p1_tokens = &state1.cooperative_assault.as_ref().unwrap().participants;
        let p2_tokens = &state2.cooperative_assault.as_ref().unwrap().participants;
        assert_eq!(p1_tokens, p2_tokens, "Same seed should produce same distribution");
    }

    #[test]
    fn distribution_sums_to_garrison() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 4);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 3)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let total: usize = state
            .cooperative_assault
            .as_ref()
            .unwrap()
            .participants
            .iter()
            .map(|p| p.assigned_garrison_tokens.len())
            .sum();
        assert_eq!(total, 4, "Total assigned should equal garrison size");
    }

    #[test]
    fn each_participant_gets_at_least_one() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 4);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 3)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let participants = &state.cooperative_assault.as_ref().unwrap().participants;
        for participant in participants {
            assert!(
                !participant.assigned_garrison_tokens.is_empty(),
                "Player {} should have at least 1 enemy",
                participant.player_id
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

            let ids1: Vec<&str> = state1.cooperative_assault.as_ref().unwrap().participants
                .iter()
                .flat_map(|p| p.assigned_garrison_tokens.iter().map(|t| t.as_str()))
                .collect();
            let ids2: Vec<&str> = state2.cooperative_assault.as_ref().unwrap().participants
                .iter()
                .flat_map(|p| p.assigned_garrison_tokens.iter().map(|t| t.as_str()))
                .collect();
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
        let dists = generate_distributions(CooperativeAssaultTarget::City, 0, &[1], 2);
        assert_eq!(dists.len(), 1);
        assert_eq!(dists[0], vec![(0, 1), (1, 1)]);
    }

    #[test]
    fn generate_distributions_three_enemies_two_players() {
        let dists = generate_distributions(CooperativeAssaultTarget::City, 0, &[1], 3);
        assert_eq!(dists.len(), 2);
        // (2,1) and (1,2)
        assert!(dists.contains(&vec![(0, 2), (1, 1)]));
        assert!(dists.contains(&vec![(0, 1), (1, 2)]));
    }

    #[test]
    fn generate_distributions_fewer_than_participants() {
        // 1 enemy, 2 players — impossible
        let dists = generate_distributions(CooperativeAssaultTarget::City, 0, &[1], 1);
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
        enter_coop_city_for_active(&mut state);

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

    /// Test-only helper: install a synthetic multi-player `enemy_assignments` combat
    /// directly so cross-player modifier/targeting isolation unit tests can inspect
    /// both players' assigned enemies side by side.
    fn install_shared_assignments_combat(state: &mut GameState, city_pos: HexCoord) {
        let coop = state.cooperative_assault.as_ref().expect("active coop state");
        let city_color = coop.city_color;
        let secondary_city_color = coop.secondary_city_color;
        let participants: Vec<PlayerId> = coop.participants.iter().map(|p| p.player_id.clone()).collect();
        let mut entries = Vec::new();
        let mut assignments: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for p in &coop.participants {
            let ids = assignments.entry(p.player_id.as_str().to_string()).or_default();
            for token in &p.assigned_garrison_tokens {
                ids.push(format!("enemy_{}", entries.len()));
                entries.push(combat::CombatEnemyEntry::map_token(city_pos, token.clone(), true));
            }
        }
        combat::execute_enter_combat_entries(
            state,
            0,
            &entries,
            true,
            Some(city_pos),
            combat::EnterCombatOptions {
                combat_context: CombatContext::CooperativeAssault,
                enemy_assignments: Some(assignments),
                city_color,
                secondary_city_color,
                cooperative_participants: participants,
                active_cooperative_participant_idx: Some(0),
                ..Default::default()
            },
        )
        .unwrap();
    }

    #[test]
    fn block_only_assigned_enemies() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        install_shared_assignments_combat(&mut state, city_pos);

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

        let mut block_count = 0usize;
        for action in &actions.actions {
            if let LegalAction::DeclareBlock {
                enemy_instance_id, ..
            } = action
            {
                block_count += 1;
                assert!(
                    p0_assigned.iter().any(|id| id == enemy_instance_id.as_str()),
                    "Block target {} should be assigned to player_0",
                    enemy_instance_id
                );
            }
        }
        assert!(
            block_count > 0,
            "Expected at least one DeclareBlock action for player_0's assigned enemy"
        );
    }

    #[test]
    fn damage_only_assigned_enemies() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        install_shared_assignments_combat(&mut state, city_pos);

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

        let mut damage_count = 0usize;
        for action in &actions.actions {
            let enemy_idx = match action {
                LegalAction::AssignDamageToHero { enemy_index, .. } => *enemy_index,
                LegalAction::AssignDamageToUnit { enemy_index, .. } => *enemy_index,
                _ => continue,
            };
            damage_count += 1;
            let enemy = &state.combat.as_ref().unwrap().enemies[enemy_idx];
            assert!(
                p0_assigned.iter().any(|id| id == enemy.instance_id.as_str()),
                "Damage target {} should be assigned to player_0",
                enemy.instance_id
            );
        }
        assert!(
            damage_count > 0,
            "Expected at least one AssignDamage action for player_0's assigned enemy"
        );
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
        enter_coop_city_for_active(&mut state);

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
        install_shared_assignments_combat(&mut state, city_pos);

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
        install_shared_assignments_combat(&mut state, city_pos);
        // Clear sequential state so single end_combat call tests legacy shared-participant reset.
        state.cooperative_assault = None;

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
        install_shared_assignments_combat(&mut state, city_pos);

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
        install_shared_assignments_combat(&mut state, city_pos);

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
        state.cooperative_assault = None;
        state.combat.as_mut().unwrap().active_cooperative_participant_idx = Some(1);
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
        assert_eq!(mana::source_dice_remaining(&state, 0), 0);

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
        assert!(state.cooperative_assault.is_some());
        enter_coop_city_for_active(&mut state);

        assert_eq!(
            state.combat.as_ref().unwrap().combat_context,
            CombatContext::CooperativeAssault
        );

        // FAQ S13: Initiator gets NO second free Source die during the assault; pre-assault
        // die hold, tokens, and Turn modifiers remain intact.
        assert_eq!(mana::source_dice_remaining(&state, 0), 0);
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
        assert_eq!(mana::source_dice_remaining(&state, 1), 1);

        // Positive control: explicit ExtraSourceDie (Mana Draw basic) unlocks powering Swiftness with DIE_1.
        let play_mana_draw = legal_combat
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW))
            .expect("Mana Draw basic should be playable in combat")
            .clone();
        apply_legal_action(&mut state, &mut undo, 0, &play_mana_draw, legal_combat.epoch).unwrap();

        assert_eq!(mana::source_dice_remaining(&state, 0), 1);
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
        assert_eq!(mana::source_dice_remaining(&state, 0), 0);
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
            enter_coop_city_for_active(&mut state);

            assert_eq!(mana::source_dice_remaining(&state, 0), 1);
            assert_eq!(mana::source_dice_remaining(&state, 1), 1);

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
                assert_eq!(mana::source_dice_remaining(&blocked, 1), 0);
                assert!(!mana::spend_source_die(&mut blocked, 1, DIE_1));
                assert_eq!(mana::source_dice_remaining(&blocked, 0), 1);
            }

            // Initiator spends DIE_0; cannot spend a second die; invitee cannot see or spend DIE_0.
            assert!(mana::spend_source_die(&mut state, 0, DIE_0));
            assert_eq!(find_die(&state, DIE_0).taken_by_player_id.as_ref(), Some(&p0_id));
            assert!(!mana::is_in_source(&state, find_die(&state, DIE_0)));
            assert_eq!(mana::source_dice_remaining(&state, 0), 0);
            assert!(!mana::spend_source_die(&mut state, 0, DIE_2));
            assert!(
                !mana::spendable_source_dice(&state, 1, mana::source_dice_budget(&state, 1)).any(|d| d.id.as_str() == DIE_0),
                "Invitee must not see initiator's held die as spendable"
            );
            assert!(!mana::spend_source_die(&mut state, 1, DIE_0));

            // Invitee spends DIE_1; cannot spend a second die.
            assert!(mana::spend_source_die(&mut state, 1, DIE_1));
            assert_eq!(find_die(&state, DIE_1).taken_by_player_id.as_ref(), Some(&p1_id));
            assert!(!mana::is_in_source(&state, find_die(&state, DIE_1)));
            assert_eq!(mana::source_dice_remaining(&state, 1), 0);
            assert!(!mana::spend_source_die(&mut state, 1, DIE_2));

            // Finish combat sequentially (either conquered or withdrawn) via pipeline EndCombatPhase.
            let mut undo = UndoStack::new();
            for p_idx in [0usize, 1] {
                if state.combat.is_none() {
                    enter_coop_city_for_active(&mut state);
                }
                {
                    let combat = state.combat.as_mut().unwrap();
                    combat.phase = CombatPhase::Attack;
                    for enemy in &mut combat.enemies {
                        enemy.is_defeated = conquer_city;
                    }
                }
                let legal_end = enumerate_legal_actions(&state, p_idx);
                apply_legal_action(
                    &mut state,
                    &mut undo,
                    p_idx,
                    &LegalAction::EndCombatPhase,
                    legal_end.epoch,
                )
                .unwrap();
            }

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
        assert!(mana::spend_source_die(&mut state, 0, DIE_0));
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
        assert_eq!(mana::source_dice_allowance(&state, 1), 4);
        assert!(is_rule_active(&state, 1, RuleOverride::BlackAsAnyColor));
        assert!(is_rule_active(&state, 1, RuleOverride::GoldAsAnyColor));
        assert_eq!(mana::source_dice_allowance(&state, 2), 1);
        assert!(!is_rule_active(&state, 2, RuleOverride::BlackAsAnyColor));
        assert!(!is_rule_active(&state, 2, RuleOverride::GoldAsAnyColor));

        // Participant 2 cannot power a card using the rerolled depleted Black die (DIE_3).
        state.players[2].hand = vec![CardId::from(CARD_SWIFTNESS)];
        state.players[2].pure_mana.clear();
        state.players[2].crystals = Crystals::default();
        let swiftness_def = mk_data::cards::get_card(CARD_SWIFTNESS).unwrap();
        let p2_uses_black = crate::card_payment::payments(
            &state,
            2,
            crate::card_payment::cost(
                &swiftness_def,
                mk_types::pending::EffectMode::Powered,
                Some(BasicManaColor::White),
            )
            .unwrap(),
        )
        .any(|payment| {
            matches!(
                payment,
                mk_types::pending::CardManaPayment::Single(
                    mk_types::pending::CardManaSource::Spend(info)
                ) if info.source_type == ManaSourceType::Die && info.die_id.as_deref() == Some(DIE_3)
            )
        });
        assert!(
            !p2_uses_black,
            "Participant 2 must not use depleted Black die DIE_3 without BlackAsAnyColor"
        );

        // Participant 1 actually powers a card using the rerolled depleted Black die (DIE_3).
        state.players[1].hand = vec![CardId::from(CARD_SWIFTNESS)];
        state.players[1].pure_mana.clear();
        state.players[1].crystals = Crystals::default();
        play_card(&mut state, 1, 0, true, None).unwrap();
        resolve_mana_source_choice_if_pending(&mut state, 1, |payment| {
            matches!(
                payment,
                mk_types::pending::CardManaPayment::Single(
                    mk_types::pending::CardManaSource::Spend(info)
                ) if info.source_type == ManaSourceType::Die && info.die_id.as_deref() == Some(DIE_3)
            )
        });
        assert_eq!(find_die(&state, DIE_3).taken_by_player_id.as_ref(), Some(&p1_id));

        // Participant 1 spends the remaining 3 Source dice (3 remaining of 4 allowance).
        for die_id in [DIE_1, DIE_2, DIE_4] {
            assert!(
                mana::spend_source_die(&mut state, 1, die_id),
                "Participant 1 should be able to spend {die_id} with Mana Storm powered allowance"
            );
            assert_eq!(find_die(&state, die_id).taken_by_player_id.as_ref(), Some(&p1_id));
        }
        assert_eq!(mana::source_dice_remaining(&state, 1), 0);

        // FAQ S14: Participant 2 still has a 1-die budget, but 0 shared dice remain in Source.
        assert_eq!(mana::source_dice_remaining(&state, 2), 1);
        assert_eq!(mana::spendable_source_dice(&state, 2, mana::source_dice_budget(&state, 2)).count(), 0);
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
            assert!(mana::spend_source_die(&mut state, 1, die_id));
        }
        assert!(!mana::spend_source_die(&mut state, 1, DIE_0));
        assert!(!mana::spend_source_die(&mut state, 1, DIE_2));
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
        let p2_spendable: Vec<&str> = mana::spendable_source_dice(&state, 2, mana::source_dice_budget(&state, 2))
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
            mana::source_dice_remaining(&state, 2),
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
        enter_coop_city_for_active(&mut state);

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
        assert_eq!(mana::source_dice_allowance(&state, 1), 2);

        assert!(mana::spend_source_die(&mut state, 0, DIE_0));
        assert!(mana::spend_source_die(&mut state, 1, DIE_2));
        assert!(mana::spend_source_die(&mut state, 1, DIE_1));

        // End combat sequentially via pipeline (p0 then p1).
        for p_idx in [0usize, 1] {
            if state.combat.is_none() {
                enter_coop_city_for_active(&mut state);
            }
            {
                let combat = state.combat.as_mut().unwrap();
                combat.phase = CombatPhase::Attack;
                for enemy in &mut combat.enemies {
                    enemy.is_defeated = true;
                }
            }
            let legal_end_combat = enumerate_legal_actions(&state, p_idx);
            apply_legal_action(
                &mut state,
                &mut undo,
                p_idx,
                &LegalAction::EndCombatPhase,
                legal_end_combat.epoch,
            )
            .unwrap();
        }

        // Owner (Goldyx) ends turn FIRST in Step 8 -> Step 8 hands off to Tovak (p1)
        // while keeping current_player_index on Goldyx (0), and must NOT wipe Tovak's
        // ReturnedSourceOpening, ExtraSourceDie, or held dice.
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

        assert_eq!(state.current_player_index, 0);
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));
        assert!(find_die(&state, DIE_0).taken_by_player_id.is_none());
        assert_eq!(
            state.pending_source_opening_returns.len(),
            1,
            "Owner ending turn first must preserve co-participant's ReturnedSourceOpening"
        );
        assert_eq!(mana::source_dice_allowance(&state, 1), 2);
        assert_eq!(find_die(&state, DIE_1).taken_by_player_id.as_ref(), Some(&p1_id));
        assert_eq!(find_die(&state, DIE_2).taken_by_player_id.as_ref(), Some(&p1_id));

        // Co-participant (Tovak) now settles Step 8 EndTurn via enumerated action ->
        // Tovak spent 2 distinct basic colors (DIE_2 Red, DIE_1 Blue), so EndTurn prompts
        // SourceOpeningDieChoice before granting Goldyx's crystal and opening SourceOpeningReroll.
        let legal_tovak_end = enumerate_legal_actions(&state, 1);
        assert!(legal_tovak_end.actions.contains(&LegalAction::EndTurn));
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::EndTurn,
            legal_tovak_end.epoch,
        )
        .unwrap();
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::SourceOpeningDieChoice { ref options, .. })
                if options.len() == 2 && options[1].die_id.as_str() == DIE_1
        ));
        let legal_die_choice = enumerate_legal_actions(&state, 1);
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice { choice_index: 1 },
            legal_die_choice.epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].crystals.blue, blue_before + 1);
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::SourceOpeningReroll { ref die_id }) if die_id.as_str() == DIE_1
        ));
        assert!(state.pending_source_opening_returns.is_empty());
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));

        // Resolve reroll choice (keep color) -> DIE_1 keeps Blue, both Tovak's dice return,
        // Step 8 completes, and turn advances to p2 (index 1 in turn_order [p0, p2, p1]).
        let legal_reroll = enumerate_legal_actions(&state, 1);
        assert!(legal_reroll
            .actions
            .contains(&LegalAction::ResolveSourceOpeningReroll { reroll: false }));
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveSourceOpeningReroll { reroll: false },
            legal_reroll.epoch,
        )
        .unwrap();
        assert!(state.pending_cooperative_assault_end_turn.is_none());
        assert_eq!(state.current_player_index, 1);
        assert_eq!(find_die(&state, DIE_1).color, ManaColor::Blue);
        assert!(find_die(&state, DIE_1).taken_by_player_id.is_none());
        assert!(find_die(&state, DIE_2).taken_by_player_id.is_none());
    }

    /// Fast-forward sequential cooperative assault participants through Pre-Move
    /// city entry and Attack-phase victory via `EndCombatPhase`.
    fn finish_coop_combat_via_pipeline(
        state: &mut GameState,
        undo: &mut crate::undo::UndoStack,
        _proposer_idx: usize,
    ) {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        while let Some(active_idx) = active_cooperative_participant_idx(state) {
            if state.combat.is_none() {
                let city_coord = state.cooperative_assault.as_ref().unwrap().city_coord;
                state.players[active_idx].move_points =
                    state.players[active_idx].move_points.max(2);
                let epoch = state.action_epoch;
                apply_legal_action(
                    state,
                    undo,
                    active_idx,
                    &LegalAction::Move {
                        target: city_coord,
                        cost: 2,
                    },
                    epoch,
                )
                .unwrap();
            }
            {
                let combat = state.combat.as_mut().unwrap();
                combat.phase = CombatPhase::Attack;
                for enemy in &mut combat.enemies {
                    enemy.is_defeated = true;
                }
            }
            let legal = enumerate_legal_actions(state, active_idx);
            assert!(legal.actions.contains(&LegalAction::EndCombatPhase));
            apply_legal_action(
                state,
                undo,
                active_idx,
                &LegalAction::EndCombatPhase,
                legal.epoch,
            )
            .unwrap();
            assert!(state.combat.is_none());
        }
    }

    #[test]
    fn step8_round_order_handoff_and_invitee_gating() {
        use crate::action_pipeline::apply_legal_action;
        use crate::client_state::to_client_state;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::cards::{CARD_SPACE_BENDING, CARD_TRANQUILITY};
        use mk_data::tactics::TACTIC_THE_RIGHT_MOMENT;
        use mk_data::units::UNIT_HERBALIST;
        use mk_types::ids::{TacticId, UnitId, UnitInstanceId};

        const INST_HERBALIST: &str = "unit_p2_herbalist";
        const INST_WOUNDED_PEASANTS: &str = "unit_p2_wounded_peasants";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);
        // Night so Space Bending powered (blue + black mana) is genuinely gated by
        // is_extra_turn_forbidden rather than Day-time black-mana rules.
        state.time_of_day = TimeOfDay::Night;

        // Turn order [p0, p1, p2], proposer is p1 -> Step 8 cyclic Round Order must be [p1, p2, p0].
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id.clone(), p2_id.clone()];
        state.current_player_index = 1;

        apply_propose(&mut state, 1, city_pos, &[0, 2], &[(1, 1), (0, 1), (2, 1)]).unwrap();
        apply_respond(&mut state, 0, true).unwrap();
        apply_respond(&mut state, 2, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 1);

        // Step 8 initialized in cyclic Round Order starting with proposer p1: [p1, p2, p0].
        let step8 = state
            .pending_cooperative_assault_end_turn
            .as_ref()
            .expect("Step 8 should be active after cooperative combat");
        assert_eq!(step8.proposer_idx, 1);
        assert_eq!(
            step8.participant_order,
            vec![p1_id.clone(), p2_id.clone(), p0_id.clone()]
        );
        // In sequential cooperative combat, all participants have fought their own combat
        // before Step 8 begins; Step 8 still orders them [p1, p2, p0].
        assert!(state.players[2]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN));
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN));

        // Client current_player_id is p1; proposer CAN activate The Right Moment (not flipped),
        // and cannot AnnounceEndOfRound during Step 8.
        state.players[1].deck.clear();
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.players[1].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        let p1_legal = enumerate_legal_actions(&state, 1);
        assert!(p1_legal.actions.contains(&LegalAction::EndTurn));
        assert!(
            p1_legal.actions.contains(&LegalAction::ActivateTactic),
            "Proposer p1 (unflipped) should still be allowed to activate The Right Moment"
        );
        assert!(!p1_legal.actions.contains(&LegalAction::AnnounceEndOfRound));
        // Exercise the Step 8 announcement guard directly on the UNFLIPPED proposer (independent of
        // ROUND_ORDER_TOKEN_FLIPPED) with an empty deck so no earlier guard masks the check,
        // and verify a rejected announcement preserves prior undo history.
        undo.save(&state);
        assert!(undo.can_undo());
        let p1_announce_err = apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            p1_legal.epoch,
        )
        .expect_err("Direct AnnounceEndOfRound must be rejected for unflipped Step 8 proposer");
        assert!(
            matches!(
                &p1_announce_err,
                crate::action_result::ApplyError::InternalError(msg)
                    if msg.contains("AnnounceEndOfRound: forbidden")
            ),
            "Unexpected proposer AnnounceEndOfRound error: {p1_announce_err:?}"
        );
        assert!(
            state.end_of_round_announced_by.is_none(),
            "Rejected proposer AnnounceEndOfRound must leave end_of_round_announced_by unchanged"
        );
        assert!(
            undo.can_undo(),
            "Rejected AnnounceEndOfRound must preserve existing undo history"
        );
        let client_before_skip = to_client_state(&state, &p1_id);
        assert_eq!(client_before_skip.current_player_id, p1_id);
        assert!(
            !client_before_skip.players[1].round_order_token_flipped,
            "Proposer must expose round_order_token_flipped == false"
        );
        assert!(
            client_before_skip.players[0].round_order_token_flipped
                && client_before_skip.players[2].round_order_token_flipped,
            "Invitees must expose round_order_token_flipped == true before skip"
        );
        assert!(
            !enumerate_legal_actions(&state, 2)
                .actions
                .contains(&LegalAction::EndTurn),
            "Non-current Step 8 participant p2 must not be able to act yet"
        );

        // Prepare p2 with EMPTY hand + deck, a ready unwounded Herbalist + wounded Peasants,
        // plus an unflipped The Right Moment tactic to prove empty hand+deck doesn't trap p2
        // in ForfeitTurn and extra-turn tactics are genuinely blocked by is_extra_turn_forbidden.
        state.players[2].hand.clear();
        state.players[2].deck.clear();
        state.players[2].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.players[2].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        state.players[2].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[2].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(INST_HERBALIST),
            unit_id: UnitId::from(UNIT_HERBALIST),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[2].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(INST_WOUNDED_PEASANTS),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: true,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        // Prepare p0 with Tranquility (healing card), a wound, Space Bending + blue/black mana,
        // and an unflipped The Right Moment tactic to verify healing is allowed while Space Bending
        // powered and The Right Moment are blocked.
        state.players[0].hand = vec![
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_SPACE_BENDING),
        ];
        state.players[0].deck.clear();
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.players[0].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].move_points = 4;

        // 1) Proposer p1 ends Step 8 -> control passes to p2 while current_player_index stays 1.
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, p1_legal.epoch)
            .unwrap();
        assert_eq!(state.current_player_index, 1);
        assert_eq!(cooperative_end_turn_participant(&state), Some(2));
        assert_eq!(to_client_state(&state, &p2_id).current_player_id, p2_id);
        assert!(state.players[2]
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN));
        assert!(!state.players[2]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));

        let p2_legal = enumerate_legal_actions(&state, 2);
        assert!(
            p2_legal.actions.contains(&LegalAction::EndTurn),
            "Step 8 participant with empty hand & deck must still get EndTurn"
        );
        assert!(!p2_legal.actions.contains(&LegalAction::ForfeitTurn));
        assert!(!p2_legal.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(!p2_legal.actions.contains(&LegalAction::ActivateTactic));
        let announce_err = apply_legal_action(
            &mut state,
            &mut undo,
            2,
            &LegalAction::AnnounceEndOfRound,
            p2_legal.epoch,
        )
        .expect_err("Direct AnnounceEndOfRound must be rejected for flipped Step 8 participant");
        assert!(
            matches!(
                &announce_err,
                crate::action_result::ApplyError::InternalError(msg)
                    if msg.contains("AnnounceEndOfRound: forbidden")
            ),
            "Unexpected AnnounceEndOfRound error: {announce_err:?}"
        );
        assert!(
            state.end_of_round_announced_by.is_none(),
            "Rejected AnnounceEndOfRound must leave end_of_round_announced_by unchanged"
        );
        let tactic_err = apply_legal_action(
            &mut state,
            &mut undo,
            2,
            &LegalAction::ActivateTactic,
            p2_legal.epoch,
        )
        .expect_err("Direct ActivateTactic (The Right Moment) must be rejected for flipped Step 8 participant");
        assert!(
            matches!(
                &tactic_err,
                crate::action_result::ApplyError::InternalError(msg)
                    if msg.contains("The Right Moment is forbidden")
            ),
            "Unexpected ActivateTactic error: {tactic_err:?}"
        );
        assert!(
            !state.players[2].flags.contains(PlayerFlags::TACTIC_FLIPPED),
            "Rejected ActivateTactic must not mutate TACTIC_FLIPPED"
        );
        assert!(
            !state.players[2].tactic_state.extra_turn_pending,
            "Rejected ActivateTactic must not set extra_turn_pending"
        );
        assert!(
            p2_legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, .. } if unit_instance_id.as_str() == INST_HERBALIST)),
            "Step 8 participant with empty hand & deck should still be able to activate healing units"
        );

        // 2) p2 ends Step 8 -> control passes to p0 while current_player_index stays 1.
        apply_legal_action(&mut state, &mut undo, 2, &LegalAction::EndTurn, p2_legal.epoch)
            .unwrap();
        assert_eq!(state.current_player_index, 1);
        assert_eq!(cooperative_end_turn_participant(&state), Some(0));
        assert_eq!(to_client_state(&state, &p0_id).current_player_id, p0_id);

        let p0_legal = enumerate_legal_actions(&state, 0);
        assert!(p0_legal.actions.contains(&LegalAction::EndTurn));
        assert!(
            p0_legal.actions.contains(&LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_TRANQUILITY),
            }),
            "Invitee p0 must be able to play Healing cards in Step 8"
        );
        assert!(!p0_legal.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(!p0_legal.actions.contains(&LegalAction::ActivateTactic));
        assert!(
            !p0_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING
            )),
            "Invitee p0 must not play Space Bending powered (Time Bending) in Step 8"
        );
        assert!(
            !p0_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::Move { .. }
                    | LegalAction::Explore { .. }
                    | LegalAction::DeclareRest
                    | LegalAction::ChallengeRampaging { .. }
                    | LegalAction::ProposeCooperativeAssault { .. }
            )),
            "Invitee p0 must not move, explore, rest, or start a new action in Step 8"
        );

        // p0 heals their wound with Tranquility, then ends Step 8.
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_TRANQUILITY),
            },
            p0_legal.epoch,
        )
        .unwrap();
        assert!(
            !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "Tranquility should heal p0's wound during Step 8"
        );

        // Give p1 and p2 cards so deferred EoR does not end the round here — we want to check multi-skip wrap.
        state.players[1].deck.push(CardId::from(CARD_MARCH));
        state.players[2].deck.push(CardId::from(CARD_MARCH));
        state.players[0].deck.push(CardId::from(CARD_MARCH));

        let p0_end = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_end.epoch)
            .unwrap();

        // Step 8 cleared, both flipped invitees (p2, p0) skipped, turn wraps back to p1.
        assert!(state.pending_cooperative_assault_end_turn.is_none());
        assert_eq!(state.current_player_index, 1);
        let client_after_skip = to_client_state(&state, &p1_id);
        assert_eq!(client_after_skip.current_player_id, p1_id);
        assert!(
            !client_after_skip.players[0].round_order_token_flipped
                && !client_after_skip.players[1].round_order_token_flipped
                && !client_after_skip.players[2].round_order_token_flipped,
            "ClientPlayer.round_order_token_flipped must clear for all players after skips"
        );
        assert!(!state.players[2]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    }

    #[test]
    fn step8_level_up_resumption_and_deferred_eor_allows_all_draws() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id.clone(), p2_id.clone()];
        state.current_player_index = 1;

        apply_propose(&mut state, 1, city_pos, &[0, 2], &[(1, 1), (0, 1), (2, 1)]).unwrap();
        apply_respond(&mut state, 0, true).unwrap();
        apply_respond(&mut state, 2, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 1);

        // Proposer p1 has EMPTY hand and EMPTY deck after combat -> would trigger auto-EoR
        // if check_round_end ran prematurely after p1's EndTurn!
        state.players[1].hand.clear();
        state.players[1].deck.clear();

        // Invitee p2 crossed level 2 (fame 3) -> triggers LevelUpReward pause during Step 8!
        state.players[2].fame = 3;
        state.players[2].hand.clear();
        state.players[2].deck = vec![CardId::from(CARD_MARCH); 6];

        // Invitee p0 also has cards in deck to verify Step 8 draw is NOT suppressed by p1's empty deck.
        state.players[0].hand.clear();
        state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];

        // 1) p1 finishes Step 8 -> EoR must still be None so p2 and p0 draw normally!
        let p1_legal = enumerate_legal_actions(&state, 1);
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, p1_legal.epoch)
            .unwrap();
        assert!(
            state.end_of_round_announced_by.is_none(),
            "Proposer's empty hand+deck must not announce EoR before invitees finish Step 8"
        );
        assert_eq!(cooperative_end_turn_participant(&state), Some(2));

        // 2) p2 calls EndTurn -> pauses on LevelUpReward while participant_order stays [p2, p0].
        let p2_legal = enumerate_legal_actions(&state, 2);
        apply_legal_action(&mut state, &mut undo, 2, &LegalAction::EndTurn, p2_legal.epoch)
            .unwrap();
        assert!(matches!(
            state.players[2].pending.active,
            Some(mk_types::pending::ActivePending::LevelUpReward(_))
        ));
        assert_eq!(
            state
                .pending_cooperative_assault_end_turn
                .as_ref()
                .unwrap()
                .participant_order,
            vec![p2_id.clone(), p0_id.clone()]
        );
        assert_eq!(state.current_player_index, 1);

        // Resolve p2's level-up skill + AA choices -> p2 draws to hand limit, then hands off to p0.
        let skill_legal = enumerate_legal_actions(&state, 2);
        let choose_skill = skill_legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ChooseLevelUpSkill { .. }))
            .cloned()
            .expect("Expected ChooseLevelUpSkill");
        apply_legal_action(&mut state, &mut undo, 2, &choose_skill, skill_legal.epoch).unwrap();

        let aa_legal = enumerate_legal_actions(&state, 2);
        let choose_aa = aa_legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. }))
            .cloned()
            .expect("Expected ChooseLevelUpAdvancedAction");
        apply_legal_action(&mut state, &mut undo, 2, &choose_aa, aa_legal.epoch).unwrap();

        assert_eq!(
            state.players[2].hand.len(),
            state.players[2].hand_limit as usize,
            "Invitee p2 must draw up to hand limit after LevelUpReward in Step 8"
        );
        assert!(state.end_of_round_announced_by.is_none());
        assert_eq!(cooperative_end_turn_participant(&state), Some(0));

        // 3) p0 finishes Step 8 -> p0 draws; EndTurn must NOT auto-announce EoR for p1.
        // Instead, flipped invitees p2 and p0 flip back (skipping their turn), and p1's next
        // unflipped turn forces AnnounceEndOfRound!
        let p0_legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_legal.epoch)
            .unwrap();

        assert!(state.pending_cooperative_assault_end_turn.is_none());
        assert_eq!(state.round, 1, "Proposer emptying hand+deck during Step 8 must not end the round before turn-start announcement");
        assert!(state.end_of_round_announced_by.is_none());
        assert_eq!(state.current_player_index, 1);
        assert!(!state.players[2].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        assert!(!state.players[0].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        let p1_next = enumerate_legal_actions(&state, 1);
        assert_eq!(p1_next.actions, vec![LegalAction::AnnounceEndOfRound]);

        // 4) When a non-participant (p2) follows Step 8, Round 1 stays active with EoR == None,
        // p1 draws its full hand at Step 8, p2 takes a regular turn, and p0's next unflipped
        // turn forces AnnounceEndOfRound.
        let mut state_non_part = setup_coop_game_with_heroes(
            city_pos,
            2,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state_non_part, city_pos);
        let np0_id = state_non_part.players[0].id.clone();
        let np2_id = state_non_part.players[2].id.clone();
        state_non_part.turn_order = vec![
            np0_id.clone(),
            state_non_part.players[1].id.clone(),
            np2_id.clone(),
        ];
        state_non_part.current_player_index = 0;

        apply_propose(&mut state_non_part, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state_non_part, 1, true).unwrap();

        let mut undo_np = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state_non_part, &mut undo_np, 0);

        // Proposer p0 empties hand+deck; last invitee p1 has empty hand and distinct deck cards;
        // non-participant p2 still has cards and takes a regular turn.
        state_non_part.players[0].hand.clear();
        state_non_part.players[0].deck.clear();
        state_non_part.players[1].hand.clear();
        state_non_part.players[1].deck = vec![CardId::from(CARD_SWIFTNESS); 5];
        state_non_part.players[2].deck = vec![CardId::from(CARD_MARCH); 6];

        let np0_end = enumerate_legal_actions(&state_non_part, 0);
        apply_legal_action(&mut state_non_part, &mut undo_np, 0, &LegalAction::EndTurn, np0_end.epoch)
            .unwrap();
        assert!(state_non_part.end_of_round_announced_by.is_none());

        let np1_end = enumerate_legal_actions(&state_non_part, 1);
        apply_legal_action(&mut state_non_part, &mut undo_np, 1, &LegalAction::EndTurn, np1_end.epoch)
            .unwrap();

        assert!(state_non_part.pending_cooperative_assault_end_turn.is_none());
        assert_eq!(state_non_part.round, 1, "Round 1 must stay active for non-participant p2's regular turn");
        assert_eq!(state_non_part.end_of_round_announced_by, None);
        assert!(state_non_part.players_with_final_turn.is_empty());
        assert_eq!(state_non_part.current_player_index, 2);
        assert_eq!(
            state_non_part.players[1].hand,
            vec![CardId::from(CARD_SWIFTNESS); 5],
            "Last Step 8 invitee must draw its full hand at Step 8"
        );
        assert!(state_non_part.players[1].deck.is_empty());

        // Non-participant p2 takes a regular turn and draws cards.
        let p2_card = state_non_part.players[2].hand[0].clone();
        let np2_play = enumerate_legal_actions(&state_non_part, 2);
        apply_legal_action(
            &mut state_non_part,
            &mut undo_np,
            2,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: p2_card,
            },
            np2_play.epoch,
        )
        .unwrap();
        let np2_end = enumerate_legal_actions(&state_non_part, 2);
        apply_legal_action(&mut state_non_part, &mut undo_np, 2, &LegalAction::EndTurn, np2_end.epoch)
            .unwrap();
        assert_eq!(state_non_part.end_of_round_announced_by, None);

        // Proposer p0's next unflipped turn forces AnnounceEndOfRound.
        assert_eq!(state_non_part.current_player_index, 0);
        let np0_next = enumerate_legal_actions(&state_non_part, 0);
        assert_eq!(np0_next.actions, vec![LegalAction::AnnounceEndOfRound]);
    }

    #[test]
    fn step8_flipped_invitee_empty_deck_does_not_declare_eor_or_swallow_proposer_extra_turn() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::tactics::TACTIC_THE_RIGHT_MOMENT;
        use mk_types::ids::TacticId;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id.clone()];
        state.current_player_index = 0;

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        // Proposer p0 activates The Right Moment during Step 8; invitee p1 has empty hand+deck.
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.players[0].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        state.players[0].hand = vec![CardId::from(CARD_MARCH); 2];
        state.players[0].deck = vec![CardId::from(CARD_MARCH); 12];
        state.players[1].hand.clear();
        state.players[1].deck.clear();

        let p0_tactic = enumerate_legal_actions(&state, 0);
        assert!(p0_tactic.actions.contains(&LegalAction::ActivateTactic));
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateTactic, p0_tactic.epoch)
            .unwrap();

        let p0_legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_legal.epoch)
            .unwrap();
        let p1_legal = enumerate_legal_actions(&state, 1);
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, p1_legal.epoch)
            .unwrap();

        // Rulebook 2d: flipped invitee p1 does NOT declare EoR at Step 8, so p0 takes
        // their extra turn with EoR still None (and draws normally at the end of it!).
        assert_eq!(state.round, 1);
        assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
        assert!(
            state.end_of_round_announced_by.is_none(),
            "Flipped invitee must not auto-declare EoR during Step 8 (Rulebook 2d)"
        );
        assert_eq!(state.current_player_index, 0);
        assert!(state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));

        // p0 plays 1 card and finishes their extra turn -> p0 draws back up to hand limit
        // (not suppressed by a premature EoR!), p1 flips back on skip without declaring EoR,
        // and p0 gets their normal turn next.
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        let p0_play = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            p0_play.epoch,
        )
        .unwrap();
        let p0_end_extra = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndTurn,
            p0_end_extra.epoch,
        )
        .unwrap();

        assert_eq!(state.round, 1);
        assert!(state.end_of_round_announced_by.is_none());
        assert!(
            state.players[0].hand.len() >= state.players[0].hand_limit as usize,
            "Proposer's extra turn must draw normally instead of being swallowed as a final turn (hand len {})",
            state.players[0].hand.len()
        );
        assert!(!state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        assert_eq!(state.current_player_index, 0);

        // After p0's next normal turn, p1's unflipped turn arrives and forces AnnounceEndOfRound.
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let p0_next_end = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndTurn,
            p0_next_end.epoch,
        )
        .unwrap();
        assert_eq!(state.current_player_index, 1);
        let p1_unflipped = enumerate_legal_actions(&state, 1);
        assert!(p1_unflipped.actions.contains(&LegalAction::AnnounceEndOfRound));
    }

    #[test]
    fn step8_stashes_and_refreshes_invitee_turn_start_tactic_pendings() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::pending::{
            ActivePending, PendingTacticDecision, SubsetSelectionKind, SubsetSelectionState,
        };

        // Part A: Invitee has deferred Rethink { pool_size: 5 } from TacticsSelection, then gets
        // Knocked Out in combat so hand shrinks to 1 wound + non-wounds in discard. Step 8 must
        // stash Rethink instead of trapping/corrupting hand/discard, then restore & refresh pool_size.
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        state.players[1].pending.active = Some(ActivePending::SubsetSelection(
            SubsetSelectionState {
                kind: SubsetSelectionKind::Rethink,
                pool_size: 5,
                max_selections: 3,
                min_selections: 0,
                selected: Vec::new(),
            },
        ));
        state.players[1].hand = vec![CardId::from(CARD_MARCH); 5];
        state.players[1].deck = vec![CardId::from(CARD_SWIFTNESS); 6];

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Simulate Knocked Out during combat: non-wounds discarded, only 1 wound left in hand.
        state.players[1].discard = vec![CardId::from(CARD_MARCH); 5];
        state.players[1].hand = vec![CardId::from(CARD_WOUND)];

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        let p0_end = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_end.epoch)
            .unwrap();

        // Entering p1's Step 8 stashes Rethink cleanly so p1 sees Step 8 EndTurn (NOT Rethink!).
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));
        assert!(state.players[1].pending.active.is_none());
        let p1_step8 = enumerate_legal_actions(&state, 1);
        assert!(p1_step8.actions.contains(&LegalAction::EndTurn));
        assert!(
            !p1_step8
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::SubsetSelect { .. } | LegalAction::SubsetConfirm)),
            "Deferred Rethink must be stashed during Step 8 rather than trapping invitee"
        );

        // Finishing p1's Step 8 draws cards, restores Rethink, and preserves combat discard
        // (not shuffled back into deck!). After p1's flipped turn is skipped and p0 takes one
        // turn, p1's actual unflipped turn refreshes Rethink pool_size to p1's current hand
        // and allows SubsetConfirm cleanly.
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, p1_step8.epoch)
            .unwrap();
        assert_eq!(state.players[1].discard.len(), 5);
        assert_eq!(state.current_player_index, 0);

        // Advance through p0's turn so p1's actual unflipped turn begins.
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let p0_turn2 = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_turn2.epoch)
            .unwrap();
        assert_eq!(state.current_player_index, 1);

        match &state.players[1].pending.active {
            Some(ActivePending::SubsetSelection(ss)) => {
                assert_eq!(ss.kind, SubsetSelectionKind::Rethink);
                assert_eq!(ss.pool_size, state.players[1].hand.len());
                assert_eq!(ss.max_selections, 3.min(state.players[1].hand.len()));
            }
            other => panic!("Expected refreshed Rethink pending on p1's turn, got {:?}", other),
        }
        let p1_rethink = enumerate_legal_actions(&state, 1);
        assert!(p1_rethink.actions.contains(&LegalAction::SubsetConfirm));
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SubsetConfirm,
            p1_rethink.epoch,
        )
        .unwrap();
        assert!(state.players[1].pending.active.is_none());

        // Part B: Invitee has deferred ManaSteal while all Source dice are Gold/Black (0 eligible).
        // Step 8 must stash ManaSteal (no deadlock!), preserve it across Step 8, and when p1's
        // actual unflipped turn arrives at an unconquered Village with 0 eligible basic dice,
        // clear ManaSteal BEFORE plunder setup so PlunderDecision is still offered.
        let mut state_b = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state_b, city_pos);
        state_b.turn_order = vec![state_b.players[0].id.clone(), state_b.players[1].id.clone()];
        state_b.current_player_index = 0;
        const DIE_G0: &str = "die_g0";
        const DIE_B0: &str = "die_b0";
        state_b.source.dice = make_source_dice(&[
            (DIE_G0, ManaColor::Gold, false),
            (DIE_B0, ManaColor::Black, true),
        ]);
        state_b.players[1].pending.active =
            Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal));

        apply_propose(&mut state_b, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state_b, 1, true).unwrap();

        let mut undo_b = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state_b, &mut undo_b, 0);

        let b0_end = enumerate_legal_actions(&state_b, 0);
        apply_legal_action(&mut state_b, &mut undo_b, 0, &LegalAction::EndTurn, b0_end.epoch)
            .unwrap();
        let b1_end = enumerate_legal_actions(&state_b, 1);
        assert!(
            b1_end.actions.contains(&LegalAction::EndTurn),
            "ManaSteal with 0 eligible basic dice must not deadlock Step 8"
        );
        apply_legal_action(&mut state_b, &mut undo_b, 1, &LegalAction::EndTurn, b1_end.epoch)
            .unwrap();
        assert!(
            matches!(
                state_b.players[1].pending.active,
                Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
            ),
            "ManaSteal remains deferred until p1's own turn so earlier rerolls can still replenish basic dice"
        );

        // Advance through p0's next turn (keeping Source dice non-basic) into p1's unflipped turn,
        // with p1 positioned at an unconquered Village to prove cleared ManaSteal doesn't block plunder.
        let village_pos = state_b.players[1].position.expect("p1 positioned on map");
        state_b.map.hexes.insert(
            village_pos.key(),
            HexState {
                coord: village_pos,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type: SiteType::Village,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state_b.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state_b.source.dice = make_source_dice(&[
            (DIE_G0, ManaColor::Gold, false),
            (DIE_B0, ManaColor::Black, true),
        ]);
        let b0_turn2 = enumerate_legal_actions(&state_b, 0);
        apply_legal_action(&mut state_b, &mut undo_b, 0, &LegalAction::EndTurn, b0_turn2.epoch)
            .unwrap();
        assert_eq!(state_b.current_player_index, 1);
        assert!(
            matches!(
                state_b.players[1].pending.active,
                Some(ActivePending::PlunderDecision)
            ),
            "Cleared ManaSteal must not suppress turn-start PlunderDecision at an unconquered Village, got {:?}",
            state_b.players[1].pending.active
        );
        let b1_turn = enumerate_legal_actions(&state_b, 1);
        assert!(
            b1_turn.actions.contains(&LegalAction::DeclinePlunder),
            "p1 must receive plunder decision actions rather than deadlocking on empty ManaSteal"
        );
    }

    #[test]
    fn step8_invitee_cannot_cast_time_bending_via_tome_or_direct_play_card() {
        use crate::action_pipeline::apply_legal_action;
        use crate::card_play::{play_card, CardPlayError};
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::cards::{
            CARD_CONCENTRATION, CARD_CRYSTALLIZE, CARD_MANA_CLAIM, CARD_SPACE_BENDING,
            CARD_TOME_OF_ALL_SPELLS,
        };
        use mk_types::pending::{ActivePending, ChoiceResolution, TomeOfAllSpellsPhase};

        const DIE_RED: &str = "die_tome_red";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Night;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        let p0_end = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_end.epoch)
            .unwrap();
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));

        // 1) When Space Bending is the ONLY spell in the offer, Tome of All Spells powered
        // must not even be offered to a Step 8 invitee (would destroy Tome for a no-op).
        state.offers.spells = vec![CardId::from(CARD_SPACE_BENDING)];
        state.players[1].hand = vec![
            CardId::from(CARD_TOME_OF_ALL_SPELLS),
            CardId::from(CARD_CONCENTRATION), // Green action card
            CardId::from(CARD_SWIFTNESS),     // White action card
            CardId::from(CARD_SPACE_BENDING), // Blue spell
        ];
        state.players[1].pure_mana = vec![
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Black,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

        let legal_only_sb = enumerate_legal_actions(&state, 1);
        assert!(
            !legal_only_sb.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_TOME_OF_ALL_SPELLS
            )),
            "Tome of All Spells powered must not be resolvable when only blocked Space Bending is in offer"
        );

        // 2) Direct play_card of Space Bending powered must reject cleanly without mutating hand/mana.
        let hand_before = state.players[1].hand.clone();
        let mana_before = state.players[1].pure_mana.len();
        assert_eq!(
            play_card(&mut state, 1, 3, true, None).unwrap_err(),
            CardPlayError::NotPowerable
        );
        assert_eq!(state.players[1].hand, hand_before);
        assert_eq!(state.players[1].pure_mana.len(), mana_before);

        // 3) When Mana Claim (Blue) + Space Bending (Blue) are in the offer and invitee discards a
        // Blue card via Tome of All Spells powered, Space Bending must be filtered out while
        // permitted same-color Mana Claim remains selectable and resolves cleanly.
        state.offers.spells = vec![
            CardId::from(CARD_MANA_CLAIM),
            CardId::from(CARD_SPACE_BENDING),
        ];
        state.source.dice = make_source_dice(&[(DIE_RED, ManaColor::Red, false)]);
        state.players[1].hand = vec![
            CardId::from(CARD_TOME_OF_ALL_SPELLS),
            CardId::from(CARD_CRYSTALLIZE), // Blue action card
        ];

        let legal_tome = enumerate_legal_actions(&state, 1);
        let play_tome = legal_tome
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_TOME_OF_ALL_SPELLS
            ))
            .cloned()
            .expect("Tome of All Spells powered is legal when another Blue offer spell exists");
        apply_legal_action(&mut state, &mut undo, 1, &play_tome, legal_tome.epoch).unwrap();

        let select_card = enumerate_legal_actions(&state, 1);
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            select_card.epoch,
        )
        .unwrap();
        match &state.players[1].pending.active {
            Some(ActivePending::TomeOfAllSpells(tome)) => {
                assert_eq!(tome.phase, TomeOfAllSpellsPhase::SelectSpell);
                assert_eq!(
                    tome.available_spells,
                    vec![CardId::from(CARD_MANA_CLAIM)],
                    "Space Bending must be filtered out while same-color Mana Claim stays available"
                );
            }
            other => panic!("Expected Tome SelectSpell with Mana Claim only, got {:?}", other),
        }

        let select_spell = enumerate_legal_actions(&state, 1);
        assert_eq!(
            select_spell.actions,
            vec![LegalAction::ResolveTomeOfAllSpells { selection_index: 0 }]
        );
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            select_spell.epoch,
        )
        .unwrap();
        assert!(
            matches!(
                &state.players[1].pending.active,
                Some(ActivePending::Choice(choice))
                    if matches!(choice.resolution, ChoiceResolution::ManaClaimModeSelect { with_curse: true, .. })
                        || matches!(choice.resolution, ChoiceResolution::ManaClaimDieSelect { with_curse: true, .. })
            ),
            "Selected powered Mana Claim must transition into ManaClaim resolution, got {:?}",
            state.players[1].pending.active
        );
    }

    #[test]
    fn step8_and_flipped_player_cannot_cast_time_bending_via_magic_talent() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::cards::{
            CARD_CRYSTALLIZE, CARD_MAGIC_TALENT, CARD_MANA_CLAIM, CARD_SPACE_BENDING,
        };
        use mk_types::pending::{ActivePending, ChoiceResolution, EffectMode};

        const DIE_RED: &str = "die_mt_red";

        // Part A: Step 8 invitee (also ROUND_ORDER_TOKEN_FLIPPED) plays Magic Talent at Night
        // with Blue+Black mana, a Blue discard, and [Space Bending, Mana Claim] in the offer.
        // Powered Space Bending must be excluded while powered Mana Claim IS offered and resolves.
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Night;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        let p0_end = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_end.epoch).unwrap();
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));

        state.offers.spells = vec![
            CardId::from(CARD_SPACE_BENDING),
            CardId::from(CARD_MANA_CLAIM),
        ];
        state.source.dice = make_source_dice(&[(DIE_RED, ManaColor::Red, false)]);
        state.players[1].hand = vec![
            CardId::from(CARD_MAGIC_TALENT),
            CardId::from(CARD_CRYSTALLIZE),
        ];
        state.players[1].pure_mana = vec![
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Black,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

        let legal_mt = enumerate_legal_actions(&state, 1);
        let play_mt = legal_mt
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAGIC_TALENT
            ))
            .cloned()
            .expect("Magic Talent basic must be playable during Step 8");
        apply_legal_action(&mut state, &mut undo, 1, &play_mt, legal_mt.epoch).unwrap();

        let mana_claim_powered_idx = match &state.players[1].pending.active {
            Some(ActivePending::Choice(choice)) => match &choice.resolution {
                ChoiceResolution::MagicTalentSpellSelect { spell_entries } => {
                    assert!(
                        !spell_entries.iter().any(|opt| {
                            opt.spell_id.as_str() == CARD_SPACE_BENDING
                                && opt.mode == EffectMode::Powered
                        }),
                        "Step 8 invitee must not be offered powered Space Bending via Magic Talent: {spell_entries:?}"
                    );
                    spell_entries
                        .iter()
                        .position(|opt| {
                            opt.spell_id.as_str() == CARD_MANA_CLAIM
                                && opt.mode == EffectMode::Powered
                        })
                        .expect("Permitted powered Mana Claim must be offered so earlier guards do not mask Space Bending block")
                }
                other => panic!("Expected MagicTalentSpellSelect, got {other:?}"),
            },
            other => panic!("Expected active Choice pending from Magic Talent, got {other:?}"),
        };

        let select_spell = enumerate_legal_actions(&state, 1);
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice {
                choice_index: mana_claim_powered_idx,
            },
            select_spell.epoch,
        )
        .unwrap();
        assert!(
            matches!(
                &state.players[1].pending.active,
                Some(ActivePending::Choice(choice))
                    if matches!(choice.resolution, ChoiceResolution::ManaClaimModeSelect { with_curse: true, .. })
                        || matches!(choice.resolution, ChoiceResolution::ManaClaimDieSelect { with_curse: true, .. })
            ),
            "Selected powered Mana Claim must transition into ManaClaim resolution, got {:?}",
            state.players[1].pending.active
        );

        // Part B: Non-Step-8 player with ROUND_ORDER_TOKEN_FLIPPED (direct flipped-token gate).
        let mut state_b = setup_coop_game(city_pos, 2);
        state_b.time_of_day = TimeOfDay::Night;
        state_b.turn_order = vec![state_b.players[0].id.clone(), state_b.players[1].id.clone()];
        state_b.current_player_index = 0;
        state_b.players[0]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
        state_b.offers.spells = vec![
            CardId::from(CARD_SPACE_BENDING),
            CardId::from(CARD_MANA_CLAIM),
        ];
        state_b.source.dice = make_source_dice(&[(DIE_RED, ManaColor::Red, false)]);
        state_b.players[0].hand = vec![
            CardId::from(CARD_MAGIC_TALENT),
            CardId::from(CARD_CRYSTALLIZE),
        ];
        state_b.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Black,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

        let mut undo_b = UndoStack::new();
        let b_legal = enumerate_legal_actions(&state_b, 0);
        let b_play_mt = b_legal
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAGIC_TALENT
            ))
            .cloned()
            .expect("Magic Talent basic must be playable for flipped player");
        apply_legal_action(&mut state_b, &mut undo_b, 0, &b_play_mt, b_legal.epoch).unwrap();

        match &state_b.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => match &choice.resolution {
                ChoiceResolution::MagicTalentSpellSelect { spell_entries } => {
                    assert!(
                        !spell_entries.iter().any(|opt| {
                            opt.spell_id.as_str() == CARD_SPACE_BENDING
                                && opt.mode == EffectMode::Powered
                        }),
                        "Flipped player outside Step 8 must not be offered powered Space Bending via Magic Talent: {spell_entries:?}"
                    );
                    assert!(
                        spell_entries.iter().any(|opt| {
                            opt.spell_id.as_str() == CARD_MANA_CLAIM
                                && opt.mode == EffectMode::Powered
                        }),
                        "Permitted powered Mana Claim must remain available for flipped player"
                    );
                }
                other => panic!("Expected MagicTalentSpellSelect, got {other:?}"),
            },
            other => panic!("Expected active Choice pending from Magic Talent, got {other:?}"),
        }
    }

    #[test]
    fn step8_invitee_can_return_interactive_skill_after_eor_announced() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
        use mk_types::ids::SkillId;
        use mk_types::state::{InteractiveSkillPayload, InteractiveSkillPlacement};

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            2,
            &[Hero::Norowas, Hero::Arythea, Hero::Tovak],
        );
        place_players_adjacent(&mut state, city_pos);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id.clone(), p2_id.clone()];
        state.current_player_index = 0;

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Simulate End of Round already announced (e.g., defensive gate test for
        // `can_player_return_interactive_skills`): only p0 is in players_with_final_turn
        // (neither Step 8 invitee p1 nor non-participant p2 is in players_with_final_turn).
        state.end_of_round_announced_by = Some(p2_id.clone());
        state.players_with_final_turn = vec![p0_id.clone()];

        // p0 placed Prayer of Weather in the interactive skill center.
        let skill_id = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);
        state.interactive_skill_center.push(InteractiveSkillPlacement {
            skill_id: skill_id.clone(),
            owner_id: p0_id.clone(),
            placement_turn: state.turn_number,
            payload: InteractiveSkillPayload::PrayerOfWeather,
        });

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        // p0 finishes Step 8 -> Step 8 control passes to invitee p1 while current_player_index stays 0.
        let p0_legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_legal.epoch)
            .unwrap();
        assert_eq!(state.current_player_index, 0);
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));

        // Active Step 8 invitee p1 must be allowed to return p0's center skill even with EoR announced
        // and p1 absent from players_with_final_turn; non-participant p2 must NOT be allowed.
        let p1_legal = enumerate_legal_actions(&state, 1);
        let return_action = LegalAction::ReturnInteractiveSkill {
            skill_id: skill_id.clone(),
        };
        assert!(
            p1_legal.actions.contains(&return_action),
            "Active Step 8 invitee must see ReturnInteractiveSkill after EoR announced"
        );
        let p2_legal = enumerate_legal_actions(&state, 2);
        assert!(
            !p2_legal.actions.contains(&return_action),
            "Non-participant outside players_with_final_turn must not see ReturnInteractiveSkill"
        );

        apply_legal_action(&mut state, &mut undo, 1, &return_action, p1_legal.epoch).unwrap();
        assert!(
            state.interactive_skill_center.is_empty(),
            "Returned Prayer of Weather placement must be removed from interactive_skill_center"
        );
    }

    #[test]
    fn step8_long_night_resumption_keeps_step8_order() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::tactics::TACTIC_LONG_NIGHT;
        use mk_types::ids::TacticId;
        use mk_types::legal_action::TacticDecisionData;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Night;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![p0_id, p1_id];
        state.current_player_index = 0;

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        // Invitee p1 has Long Night tactic (unflipped), 1 card in deck, and 4 cards in discard ->
        // drawing up to hand_limit 5 empties deck mid-draw and pauses at AfterLongNight.
        state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_LONG_NIGHT));
        state.players[1].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        state.players[1].hand.clear();
        state.players[1].deck = vec![CardId::from(CARD_MARCH)];
        state.players[1].discard = vec![CardId::from(CARD_SWIFTNESS); 4];

        let p0_legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_legal.epoch)
            .unwrap();

        let p1_legal = enumerate_legal_actions(&state, 1);
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, p1_legal.epoch)
            .unwrap();
        assert_eq!(state.players[1].end_turn_step, EndTurnStage::AfterLongNight);
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));

        let ln_legal = enumerate_legal_actions(&state, 1);
        assert!(ln_legal.actions.contains(&LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightActivate,
        }));
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::LongNightActivate,
            },
            ln_legal.epoch,
        )
        .unwrap();

        assert!(state.pending_cooperative_assault_end_turn.is_none());
        assert_eq!(state.players[1].end_turn_step, EndTurnStage::Start);
        assert!(!state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        assert_eq!(state.current_player_index, 0);
        assert!(
            state.players[1].hand.len() > 1,
            "Long Night should replenish deck and continue Step 8 draw for invitee"
        );
    }

    #[test]
    fn step8_proposer_time_bending_runs_after_all_participants_finish() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::cards::CARD_SPACE_BENDING;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Night;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![p0_id, p1_id];
        state.current_player_index = 0;

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        // Proposer p0 plays Space Bending powered (Time Bending) during Step 8.
        state.players[0].hand = vec![CardId::from(CARD_SPACE_BENDING)];
        state.players[0].play_area = vec![CardId::from(CARD_MARCH)];
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Black,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        state.players[1].deck = vec![CardId::from(CARD_MARCH); 6];

        let p0_play = enumerate_legal_actions(&state, 0);
        let play_sb = p0_play
            .actions
            .iter()
            .find(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING
            ))
            .cloned()
            .expect("Proposer should be allowed to play Space Bending powered in Step 8");
        apply_legal_action(&mut state, &mut undo, 0, &play_sb, p0_play.epoch).unwrap();

        let p0_end = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_end.epoch)
            .unwrap();
        // Step 8 must still run for invitee p1 before p0's Time Bent extra turn begins!
        assert_eq!(cooperative_end_turn_participant(&state), Some(1));
        assert!(
            state
                .pending_cooperative_assault_end_turn
                .as_ref()
                .unwrap()
                .proposer_time_bending
        );

        let p1_end = enumerate_legal_actions(&state, 1);
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, p1_end.epoch)
            .unwrap();

        // Now p0 starts their Time Bent extra turn; p1's flipped token stays flipped until after!
        assert!(state.pending_cooperative_assault_end_turn.is_none());
        assert_eq!(state.current_player_index, 0);
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::IS_TIME_BENT_TURN));
        assert!(
            state.players[1]
                .flags
                .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
            "Invitee's flipped token must remain flipped during proposer's Time Bent extra turn"
        );
    }

    #[test]
    fn issue_1365_immediate_pending_precedes_modal_cooperative_proposal_and_blocks_return_skill() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
        use mk_types::effect::CardEffect;
        use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Norowas, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p0_id, p1_id, p2_id];
        state.current_player_index = 0;

        // Player 0 places an interactive skill in the center so other players could return it
        // during normal turns.
        let skill_id = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);
        state.players[0].skills.push(skill_id.clone());
        let mut undo = UndoStack::new();
        let epoch0 = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseSkill {
                skill_id: skill_id.clone(),
            },
            epoch0,
        )
        .unwrap();

        // Player 0 proposes to Player 1 only (Player 2 is non-invited).
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 2), (1, 1)]).unwrap();

        // 1. Modal proposal gating: non-invited Player 2 must NOT get ReturnInteractiveSkill.
        assert_eq!(
            enumerate_legal_actions(&state, 2).actions,
            Vec::<LegalAction>::new(),
            "non-invited 3rd player must get [] while cooperative proposal is pending"
        );

        // 2. Precedence alignment: when an immediate blocking pending exists alongside a pending
        // cooperative proposal, the immediate pending takes priority for both engine and focus.
        state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: Some(skill_id),
            unit_instance_id: None,
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainMove { amount: 1 },
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));

        let p1_actions = enumerate_legal_actions(&state, 1).actions;
        assert_eq!(
            p1_actions,
            vec![
                LegalAction::ResolveChoice { choice_index: 0 },
                LegalAction::ResolveChoice { choice_index: 1 },
            ],
            "immediate blocking pending must take priority over RespondToCooperativeProposal"
        );
        assert_eq!(
            enumerate_legal_actions(&state, 0).actions,
            Vec::<LegalAction>::new(),
            "proposer must get [] while an immediate blocking pending is active"
        );
    }

    #[test]
    fn issue_1365_modal_proposal_gating_and_focus_precedence_matrix() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::{
            enumerate_legal_actions, enumerate_legal_actions_with_undo,
            immediate_blocking_pending_player_idx, interactive_player_id,
        };
        use crate::undo::UndoStack;
        use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
        use mk_types::effect::CardEffect;
        use mk_types::pending::{
            ActivePending, ChoiceResolution, PendingChoice, PendingTacticDecision,
        };

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Norowas, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id.clone(), p2_id.clone()];
        state.current_player_index = 0;

        // Place an interactive skill in the center so non-active players would otherwise see
        // ReturnInteractiveSkill during PlayerTurns.
        let skill_id = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);
        state.players[0].skills.push(skill_id.clone());
        let mut undo = UndoStack::new();
        let epoch0 = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseSkill {
                skill_id: skill_id.clone(),
            },
            epoch0,
        )
        .unwrap();

        // Propose to [1, 2] via the action pipeline so undo_stack has a reversible snapshot.
        let propose = LegalAction::ProposeCooperativeAssault {
            hex_coord: city_pos,
            invited_player_idxs: vec![1, 2],
            distribution: vec![(0, 1), (1, 1), (2, 1)],
        };
        let epoch1 = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &propose, epoch1).unwrap();

        assert_eq!(immediate_blocking_pending_player_idx(&state), None);
        assert_eq!(next_cooperative_responder_idx(&state), Some(1));
        assert_eq!(interactive_player_id(&state), Some(&p1_id));
        assert_eq!(
            enumerate_legal_actions(&state, 0).actions,
            vec![LegalAction::CancelCooperativeProposal]
        );
        assert_eq!(
            enumerate_legal_actions_with_undo(&state, 0, &undo).actions,
            vec![LegalAction::CancelCooperativeProposal, LegalAction::Undo]
        );

        // Turn-start tactic pending on an invitee must NOT be treated as an immediate blocking
        // pending, so cooperative proposal responses remain prioritized.
        state.players[1].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::Preparation {
                deck_snapshot: Vec::new(),
            },
        ));
        assert_eq!(immediate_blocking_pending_player_idx(&state), None);
        assert_eq!(interactive_player_id(&state), Some(&p1_id));
        assert_eq!(
            enumerate_legal_actions(&state, 1).actions,
            vec![
                LegalAction::RespondToCooperativeProposal { accept: true },
                LegalAction::RespondToCooperativeProposal { accept: false },
            ]
        );
        state.players[1].pending.active = None;

        // Player 1 accepts: focus advances to Player 2, and already-accepted Player 1 gets []
        // (no ReturnInteractiveSkill leak).
        let epoch2 = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::RespondToCooperativeProposal { accept: true },
            epoch2,
        )
        .unwrap();
        assert_eq!(next_cooperative_responder_idx(&state), Some(2));
        assert_eq!(interactive_player_id(&state), Some(&p2_id));
        assert_eq!(
            enumerate_legal_actions_with_undo(&state, 1, &undo).actions,
            Vec::<LegalAction>::new(),
            "already-accepted invitee must get [] while waiting on other invitees"
        );
        assert_eq!(
            enumerate_legal_actions_with_undo(&state, 0, &undo).actions,
            vec![LegalAction::CancelCooperativeProposal],
            "RespondToCooperativeProposal checkpoints undo, leaving only Cancel for proposer"
        );

        // Immediate blocking pending on Player 1 (already accepted) overrides the pending
        // proposal for BOTH focus and legal actions (even blocking unresponded Player 2 and
        // proposer Player 0).
        state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: Some(skill_id.clone()),
            unit_instance_id: None,
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainMove { amount: 1 },
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        assert_eq!(immediate_blocking_pending_player_idx(&state), Some(1));
        assert_eq!(interactive_player_id(&state), Some(&p1_id));
        assert_eq!(
            enumerate_legal_actions(&state, 0).actions,
            Vec::<LegalAction>::new()
        );
        assert_eq!(
            enumerate_legal_actions(&state, 2).actions,
            Vec::<LegalAction>::new()
        );
        assert_eq!(
            enumerate_legal_actions(&state, 1).actions,
            vec![
                LegalAction::ResolveChoice { choice_index: 0 },
                LegalAction::ResolveChoice { choice_index: 1 },
            ],
            "immediate pending owner must receive both ResolveChoice options"
        );
        state.players[1].pending.active = None;

        // Cancelling the proposal restores out-of-turn ReturnInteractiveSkill for non-active
        // players in mk-engine (online mode preserved).
        let epoch3 = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::CancelCooperativeProposal,
            epoch3,
        )
        .unwrap();
        assert_eq!(next_cooperative_responder_idx(&state), None);
        assert_eq!(interactive_player_id(&state), Some(&p0_id));
        assert!(
            enumerate_legal_actions(&state, 1)
                .actions
                .contains(&LegalAction::ReturnInteractiveSkill {
                    skill_id: skill_id.clone(),
                }),
            "engine out-of-turn ReturnInteractiveSkill must resume once proposal is cancelled"
        );

        // TacticsSelection ignores pending_cooperative_assault and focuses current_tactic_selector.
        state.round_phase = RoundPhase::TacticsSelection;
        state.current_tactic_selector = Some(p2_id.clone());
        state.pending_cooperative_assault = Some(CooperativeAssaultProposal {
            target: Default::default(),
            proposer_idx: 0,
            hex_coord: city_pos,
            invited_player_idxs: vec![1],
            accepted_player_idxs: vec![],
            distribution: vec![(0, 2), (1, 1)],
        });
        assert_eq!(immediate_blocking_pending_player_idx(&state), None);
        assert_eq!(next_cooperative_responder_idx(&state), None);
        assert_eq!(interactive_player_id(&state), Some(&p2_id));
        assert_eq!(
            enumerate_legal_actions(&state, 1).actions,
            Vec::<LegalAction>::new()
        );
    }

    #[test]
    fn coop_assault_wolfs_howl_return_scopes_targets_to_faced_enemies() {
        use crate::action_pipeline::apply_legal_action;
        use crate::combat_resolution::{
            effective_enemy_armor, effective_enemy_attack, enemy_definition,
        };
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::enemies::ENEMY_SHADOW;
        use mk_data::skills::SKILL_WOLFHAWK_WOLFS_HOWL;
        use mk_types::ids::SkillId;

        let city_pos = HexCoord::new(2, 0);
        let skill_id = SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL);
        let return_action = LegalAction::ReturnInteractiveSkill {
            skill_id: skill_id.clone(),
        };

        // Subcase A: 2 garrison enemies assigned 1 each to p0 (Wolfhawk) and p1 (Tovak);
        // p2 (Arythea) is NOT a cooperative assault participant.
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            2,
            &[Hero::Wolfhawk, Hero::Tovak, Hero::Arythea],
        );
        place_players_adjacent(&mut state, city_pos);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id.clone(), p2_id.clone()];
        state.current_player_index = 0;
        state.players[0].skills = vec![skill_id.clone()];

        let mut undo = UndoStack::new();
        let use_legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseSkill {
                skill_id: skill_id.clone(),
            },
            use_legal.epoch,
        )
        .unwrap();
        assert_eq!(state.interactive_skill_center.len(), 1);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        install_shared_assignments_combat(&mut state, city_pos);
        state.cooperative_assault = None;
        state.combat.as_mut().unwrap().active_cooperative_participant_idx = Some(1);

        // Non-participant p2 cannot return Wolf's Howl during the coop assault.
        let p2_legal = enumerate_legal_actions(&state, 2);
        assert!(
            !p2_legal.actions.contains(&return_action),
            "Non-participant p2 must not see ReturnInteractiveSkill for Wolf's Howl"
        );
        assert!(apply_legal_action(&mut state, &mut undo, 2, &return_action, p2_legal.epoch).is_err());

        // Participant p1 CAN return Wolf's Howl, and only targets p1's own faced enemy.
        let (p0_enemy_idx, p1_enemy_idx, p0_enemy_id, p1_enemy_id) = {
            let combat = state.combat.as_ref().unwrap();
            let assignments = combat.enemy_assignments.as_ref().unwrap();
            let p0_eid = assignments[p0_id.as_str()][0].clone();
            let p1_eid = assignments[p1_id.as_str()][0].clone();
            let p0_idx = combat
                .enemies
                .iter()
                .position(|e| e.instance_id.as_str() == p0_eid)
                .unwrap();
            let p1_idx = combat
                .enemies
                .iter()
                .position(|e| e.instance_id.as_str() == p1_eid)
                .unwrap();
            (p0_idx, p1_idx, p0_eid, p1_eid)
        };
        let p0_armor_before = {
            let combat = state.combat.as_ref().unwrap();
            let enemy = &combat.enemies[p0_enemy_idx];
            let def = enemy_definition(enemy).unwrap();
            effective_enemy_armor(combat, enemy, def, &state.active_modifiers, &p0_id, 0)
        };
        let (p1_armor_before, p1_attack_before) = {
            let combat = state.combat.as_ref().unwrap();
            let enemy = &combat.enemies[p1_enemy_idx];
            let def = enemy_definition(enemy).unwrap();
            (
                effective_enemy_armor(combat, enemy, def, &state.active_modifiers, &p1_id, 0),
                effective_enemy_attack(combat, enemy, def, 0, &state.active_modifiers, &p1_id)
                    .damage,
            )
        };

        let p1_legal = enumerate_legal_actions(&state, 1);
        assert!(p1_legal.actions.contains(&return_action));
        apply_legal_action(&mut state, &mut undo, 1, &return_action, p1_legal.epoch).unwrap();

        // Must NOT prompt across p0's enemy: single faced enemy auto-resolves both reductions.
        assert!(
            state.players[1].pending.active.is_none(),
            "Player 1 facing 1 enemy must auto-resolve without targeting Player 0's enemy"
        );
        let combat = state.combat.as_ref().unwrap();
        let p0_enemy = &combat.enemies[p0_enemy_idx];
        let p0_def = enemy_definition(p0_enemy).unwrap();
        assert_eq!(
            effective_enemy_armor(combat, p0_enemy, p0_def, &state.active_modifiers, &p0_id, 0),
            p0_armor_before,
            "Player 0's enemy must remain unaffected"
        );
        let p1_enemy = &combat.enemies[p1_enemy_idx];
        let p1_def = enemy_definition(p1_enemy).unwrap();
        assert_eq!(
            effective_enemy_armor(combat, p1_enemy, p1_def, &state.active_modifiers, &p1_id, 0),
            p1_armor_before.saturating_sub(1).max(1)
        );
        assert_eq!(
            effective_enemy_attack(combat, p1_enemy, p1_def, 0, &state.active_modifiers, &p1_id)
                .damage,
            p1_attack_before.saturating_sub(1)
        );
        assert!(!p0_enemy_id.is_empty() && p0_enemy_id != p1_enemy_id);

        // Subcase B: Player 1 faces only Shadow (ArcaneImmunity), Player 0 faces Prowlers (no AI).
        // Returning Wolf's Howl as Player 1 must skip Armor -1 (cannot hit Player 0's Prowlers)
        // and auto-apply Attack -1 to Player 1's Shadow.
        let mut state_b = setup_coop_game_with_heroes(
            city_pos,
            2,
            &[Hero::Wolfhawk, Hero::Tovak, Hero::Arythea],
        );
        place_players_adjacent(&mut state_b, city_pos);
        {
            let hex = state_b.map.hexes.get_mut(&city_pos.key()).unwrap();
            hex.enemies.clear();
            hex.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SHADOW, 1)),
                color: EnemyColor::Brown,
                is_revealed: true,
            });
            hex.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                color: EnemyColor::Gray,
                is_revealed: true,
            });
        }
        state_b.turn_order = vec![p0_id.clone(), p1_id.clone(), p2_id];
        state_b.current_player_index = 0;
        state_b.players[0].skills = vec![skill_id.clone()];

        let mut undo_b = UndoStack::new();
        let use_legal_b = enumerate_legal_actions(&state_b, 0);
        apply_legal_action(
            &mut state_b,
            &mut undo_b,
            0,
            &LegalAction::UseSkill { skill_id },
            use_legal_b.epoch,
        )
        .unwrap();

        apply_propose(&mut state_b, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state_b, 1, true).unwrap();
        install_shared_assignments_combat(&mut state_b, city_pos);
        state_b.cooperative_assault = None;
        state_b.combat.as_mut().unwrap().active_cooperative_participant_idx = Some(1);

        let (prowlers_idx, shadow_idx) = {
            let combat = state_b.combat.as_ref().unwrap();
            let assignments = combat.enemy_assignments.as_ref().unwrap();
            let p0_eid = &assignments[p0_id.as_str()][0];
            let p1_eid = &assignments[p1_id.as_str()][0];
            let i0 = combat
                .enemies
                .iter()
                .position(|e| e.instance_id.as_str() == p0_eid)
                .unwrap();
            let i1 = combat
                .enemies
                .iter()
                .position(|e| e.instance_id.as_str() == p1_eid)
                .unwrap();
            assert_eq!(enemy_definition(&combat.enemies[i0]).unwrap().id, ENEMY_PROWLERS);
            assert_eq!(enemy_definition(&combat.enemies[i1]).unwrap().id, ENEMY_SHADOW);
            (i0, i1)
        };

        let (prowlers_armor_before, shadow_attack_before) = {
            let combat_b = state_b.combat.as_ref().unwrap();
            let prowlers = &combat_b.enemies[prowlers_idx];
            let prowlers_def = enemy_definition(prowlers).unwrap();
            let shadow = &combat_b.enemies[shadow_idx];
            let shadow_def = enemy_definition(shadow).unwrap();
            (
                effective_enemy_armor(
                    combat_b,
                    prowlers,
                    prowlers_def,
                    &state_b.active_modifiers,
                    &p0_id,
                    0,
                ),
                effective_enemy_attack(
                    combat_b,
                    shadow,
                    shadow_def,
                    0,
                    &state_b.active_modifiers,
                    &p1_id,
                )
                .damage,
            )
        };
        let p1_legal_b = enumerate_legal_actions(&state_b, 1);
        apply_legal_action(&mut state_b, &mut undo_b, 1, &return_action, p1_legal_b.epoch).unwrap();

        assert!(state_b.players[1].pending.active.is_none());
        let combat_b = state_b.combat.as_ref().unwrap();
        let prowlers = &combat_b.enemies[prowlers_idx];
        let prowlers_def = enemy_definition(prowlers).unwrap();
        assert_eq!(
            effective_enemy_armor(
                combat_b,
                prowlers,
                prowlers_def,
                &state_b.active_modifiers,
                &p0_id,
                0,
            ),
            prowlers_armor_before,
            "Player 1 facing only Shadow must NOT apply Armor -1 to Player 0's Prowlers"
        );
        let shadow = &combat_b.enemies[shadow_idx];
        let shadow_def = enemy_definition(shadow).unwrap();
        assert_eq!(
            effective_enemy_attack(
                combat_b,
                shadow,
                shadow_def,
                0,
                &state_b.active_modifiers,
                &p1_id,
            )
            .damage,
            shadow_attack_before - 1,
            "Player 1's Shadow in Blue City must receive Attack -1"
        );
    }

    #[test]
    fn coop_assault_wolfs_howl_preserves_deferred_tactic_pending() {
        use crate::action_pipeline::{apply_legal_action, build_turn_start_tactic_pending};
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::skills::SKILL_WOLFHAWK_WOLFS_HOWL;
        use mk_data::tactics::TACTIC_MANA_STEAL;
        use mk_types::ids::SkillId;
        use mk_types::pending::{ActivePending, ChoiceResolution, PendingTacticDecision};

        const DIE_0: &str = "mana_steal_die_0";

        let city_pos = HexCoord::new(2, 0);
        // 3 garrison enemies: 1 assigned to proposer (p0), 2 assigned to invitee (p1).
        let mut state = setup_coop_game_with_heroes(city_pos, 3, &[Hero::Wolfhawk, Hero::Tovak]);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;
        state.source.dice = make_source_dice(&[(DIE_0, ManaColor::Green, false)]);

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![p0_id, p1_id];
        state.current_player_index = 0;

        let skill_id = SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL);
        state.players[0].skills = vec![skill_id.clone()];

        // p1 holds a deferred Mana Steal turn-start tactic pending waiting for p1's turn.
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
        state.players[1].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        state.players[1].pending.active =
            build_turn_start_tactic_pending(&state, 1, TACTIC_MANA_STEAL);
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
        ));

        let mut undo = UndoStack::new();
        let use_legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseSkill {
                skill_id: skill_id.clone(),
            },
            use_legal.epoch,
        )
        .unwrap();

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 2)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        install_shared_assignments_combat(&mut state, city_pos);
        state.cooperative_assault = None;
        state.combat.as_mut().unwrap().active_cooperative_participant_idx = Some(1);
        state.players[1].pending.stash_turn_start_pending();

        // p1 faces 2 enemies, so returning Wolf's Howl opens Armor target -> Attack target choices.
        let p1_legal = enumerate_legal_actions(&state, 1);
        let return_action = LegalAction::ReturnInteractiveSkill { skill_id };
        assert!(p1_legal.actions.contains(&return_action));
        apply_legal_action(&mut state, &mut undo, 1, &return_action, p1_legal.epoch).unwrap();

        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::Choice(ref c))
                if matches!(c.resolution, ChoiceResolution::WolfsHowlArmorTarget { ref eligible_enemy_ids } if eligible_enemy_ids.len() == 2)
        ));
        let armor_legal = enumerate_legal_actions(&state, 1);
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice { choice_index: 0 },
            armor_legal.epoch,
        )
        .unwrap();

        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::Choice(ref c))
                if matches!(c.resolution, ChoiceResolution::WolfsHowlAttackTarget { ref eligible_enemy_ids } if eligible_enemy_ids.len() == 2)
        ));
        let attack_legal = enumerate_legal_actions(&state, 1);
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice { choice_index: 0 },
            attack_legal.epoch,
        )
        .unwrap();

        assert!(
            state.players[1].pending.active.is_none(),
            "Deferred Mana Steal turn-start tactic pending must stay stashed during sequential cooperative combat"
        );
        assert!(
            matches!(
                state.players[1].pending.stashed_turn_start_pending.as_deref(),
                Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
            ),
            "Deferred Mana Steal must remain in stashed_turn_start_pending until Step 8 finishes"
        );
    }

    #[test]
    fn coop_assault_natures_vengeance_blocks_waiting_participant_both_initiatives() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions_with_undo;
        use crate::undo::UndoStack;
        use mk_data::skills::SKILL_BRAEVALAR_NATURES_VENGEANCE;
        use mk_types::ids::{EnemyId, SkillId};
        use mk_types::modifier::{EnemyStat, ModifierEffect, ModifierSource};
        use mk_types::state::InteractiveSkillPayload;

        let city_pos = HexCoord::new(2, 0);
        let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);
        let return_action = LegalAction::ReturnInteractiveSkill {
            skill_id: skill_id.clone(),
        };

        // Both initiatives:
        // - proposer_is_fighter = true: Braevalar (p0) proposes & fights first; waiting invitee (p1) blocked.
        // - proposer_is_fighter = false: Tovak (p0) proposes, Braevalar (p1) accepts & fights; waiting proposer (p0) blocked.
        for proposer_is_fighter in [true, false] {
            let heroes = if proposer_is_fighter {
                [Hero::Braevalar, Hero::Tovak]
            } else {
                [Hero::Tovak, Hero::Braevalar]
            };
            let (fighter_idx, waiter_idx) = if proposer_is_fighter { (0, 1) } else { (1, 0) };
            let mut state = setup_coop_game_with_heroes(city_pos, 2, &heroes);
            place_players_adjacent(&mut state, city_pos);
            let p0_id = state.players[0].id.clone();
            let p1_id = state.players[1].id.clone();
            state.turn_order = vec![p0_id, p1_id];
            state.current_player_index = 0;
            state.players[fighter_idx].skills = vec![skill_id.clone()];

            apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
            apply_respond(&mut state, 1, true).unwrap();
            if !proposer_is_fighter {
                state.cooperative_assault.as_mut().unwrap().active_participant_idx = 1;
            }
            enter_coop_city_for_active(&mut state);
            // Force a non-summoner enemy so Nature's Vengeance has an eligible target.
            state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from(ENEMY_PROWLERS);

            let mut undo = UndoStack::new();
            let use_legal = enumerate_legal_actions_with_undo(&state, fighter_idx, &undo);
            apply_legal_action(
                &mut state,
                &mut undo,
                fighter_idx,
                &LegalAction::UseSkill {
                    skill_id: skill_id.clone(),
                },
                use_legal.epoch,
            )
            .unwrap();
            assert_eq!(state.interactive_skill_center.len(), 1);
            assert!(!undo.is_checkpoint_active());

            let waiter_legal = enumerate_legal_actions_with_undo(&state, waiter_idx, &undo);
            assert!(
                !waiter_legal.actions.contains(&return_action),
                "Waiting participant {waiter_idx} must not see ReturnInteractiveSkill (proposer_is_fighter={proposer_is_fighter})"
            );
            assert!(
                apply_legal_action(
                    &mut state,
                    &mut undo,
                    waiter_idx,
                    &return_action,
                    waiter_legal.epoch,
                )
                .is_err(),
                "Waiting participant {waiter_idx} direct return must fail (proposer_is_fighter={proposer_is_fighter})"
            );
            assert_eq!(state.interactive_skill_center.len(), 1);
            assert!(!undo.is_checkpoint_active());
        }

        // Control: active cooperative participant (invitee p1) facing an eligible enemy CAN return
        // Nature's Vengeance placed by p0.
        let mut active_state = setup_coop_game_with_heroes(city_pos, 2, &[Hero::Braevalar, Hero::Tovak]);
        place_players_adjacent(&mut active_state, city_pos);
        let p0_id = active_state.players[0].id.clone();
        let p1_id = active_state.players[1].id.clone();
        active_state.turn_order = vec![p0_id, p1_id.clone()];
        active_state.current_player_index = 0;
        active_state.players[0].skills = vec![skill_id.clone()];
        crate::skills::skills_interactive::place_skill_in_center(
            &mut active_state,
            0,
            &skill_id,
            InteractiveSkillPayload::NaturesVengeance,
        );
        apply_propose(&mut active_state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut active_state, 1, true).unwrap();
        active_state.cooperative_assault.as_mut().unwrap().active_participant_idx = 1;
        enter_coop_city_for_active(&mut active_state);
        active_state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from(ENEMY_PROWLERS);

        let mut active_undo = UndoStack::new();
        let p1_legal = enumerate_legal_actions_with_undo(&active_state, 1, &active_undo);
        assert!(p1_legal.actions.contains(&return_action));
        apply_legal_action(&mut active_state, &mut active_undo, 1, &return_action, p1_legal.epoch)
            .unwrap();
        assert!(active_state.interactive_skill_center.is_empty());
        assert!(active_state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Skill { skill_id: sid, player_id }
                    if *sid == skill_id && *player_id == p1_id
            ) && matches!(
                m.effect,
                ModifierEffect::EnemyStat {
                    stat: EnemyStat::Attack,
                    amount: -1,
                    ..
                }
            )
        }));
    }

    #[test]
    fn step8_preserves_stashed_turn_start_tactic_across_step8_choice() {
        use crate::action_pipeline::{apply_legal_action, build_turn_start_tactic_pending};
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_data::skills::SKILL_ARYTHEA_DARK_FIRE_MAGIC;
        use mk_data::tactics::TACTIC_MANA_STEAL;
        use mk_types::ids::SkillId;
        use mk_types::pending::{ActivePending, PendingTacticDecision};

        const DIE_0: &str = "step8_mana_steal_die_0";

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;
        state.source.dice = make_source_dice(&[(DIE_0, ManaColor::Green, false)]);
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        let dark_fire = SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC);
        state.players[1].skills.push(dark_fire.clone());
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
        state.players[1].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        state.players[1].pending.active =
            build_turn_start_tactic_pending(&state, 1, TACTIC_MANA_STEAL);
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
        ));

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        finish_coop_combat_via_pipeline(&mut state, &mut undo, 0);

        let p0_end = enumerate_legal_actions(&state, 0);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, p0_end.epoch)
            .unwrap();

        assert_eq!(cooperative_end_turn_participant(&state), Some(1));
        assert!(state.players[1].pending.active.is_none());
        assert!(state.players[1].pending.stashed_turn_start_pending.is_some());

        // Resolve a skill PendingChoice while in Step 8 -> must keep ManaSteal stashed until Step 8 EndTurn.
        let p1_step8_use = enumerate_legal_actions(&state, 1);
        assert!(p1_step8_use
            .actions
            .contains(&LegalAction::UseSkill { skill_id: dark_fire.clone() }));
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::UseSkill { skill_id: dark_fire },
            p1_step8_use.epoch,
        )
        .unwrap();
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::Choice(_))
        ));

        let p1_choice = enumerate_legal_actions(&state, 1);
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice { choice_index: 0 },
            p1_choice.epoch,
        )
        .unwrap();

        assert!(
            state.players[1].pending.active.is_none(),
            "Step 8 ResolveChoice must NOT prematurely restore Step-8-stashed ManaSteal"
        );
        assert!(state.players[1].pending.stashed_turn_start_pending.is_some());

        // Ending p1's Step 8 restores ManaSteal cleanly back into pending.active.
        let p1_end = enumerate_legal_actions(&state, 1);
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, p1_end.epoch)
            .unwrap();
        assert!(state.players[1].pending.stashed_turn_start_pending.is_none());
        assert!(
            matches!(
                state.players[1].pending.active,
                Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
            ),
            "Finishing Step 8 must restore stashed ManaSteal pending"
        );
    }

    // ---- Issue #471: Sequential Cooperative Combat Behavioral Proofs ----

    #[test]
    fn issue_471_explored_city_deferred_garrison_enumerates_and_draws_face_down() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 0);
        // Explored city has empty hex.enemies; garrison size comes from mk_data::city_garrison.
        state.cities.insert(
            city_pos.key(),
            CityState {
                color: BasicManaColor::Blue,
                garrison: Vec::new(),
                level: 2,
                secondary_color: None,
                partner_coord: None,
            },
        );
        place_players_adjacent(&mut state, city_pos);
        let expected_len =
            mk_data::city_garrison::get_scaled_city_garrison(BasicManaColor::Blue, 2).len();
        assert!(expected_len >= 2);

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let propose = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::ProposeCooperativeAssault { hex_coord, .. } if *hex_coord == city_pos
                )
            })
            .expect("ProposeCooperativeAssault must enumerate on explored city with empty hex.enemies")
            .clone();

        let mut undo = UndoStack::new();
        crate::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, &propose, legal.epoch)
            .unwrap();
        let resp_legal = crate::legal_actions::enumerate_legal_actions(&state, 1);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::RespondToCooperativeProposal { accept: true },
            resp_legal.epoch,
        )
        .unwrap();

        assert!(state.combat.is_none(), "Agreement opens Pre-Move window");
        assert!(state.cooperative_assault.is_some());
        let city_hex = state.map.hexes.get(&city_pos.key()).unwrap();
        assert_eq!(city_hex.enemies.len(), expected_len);
        assert!(
            city_hex.enemies.iter().all(|e| !e.is_revealed),
            "Drawn city defenders must start face-down until each participant enters"
        );
    }

    #[test]
    fn full_cooperation_4p_level_14_undrawn_city_enumerates_without_panic() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 0);
        state.cities.insert(
            city_pos.key(),
            CityState {
                color: BasicManaColor::Blue,
                garrison: Vec::new(),
                level: 14,
                secondary_color: None,
                partner_coord: None,
            },
        );
        place_players_adjacent(&mut state, city_pos);
        let expected_len =
            mk_data::city_garrison::get_scaled_city_garrison(BasicManaColor::Blue, 14).len() as u32;
        assert_eq!(
            city_garrison_size(&state, city_pos, state.map.hexes.get(&city_pos.key()).unwrap()),
            expected_len
        );

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::ProposeCooperativeAssault { hex_coord, .. } if *hex_coord == city_pos
            )),
            "ProposeCooperativeAssault must enumerate for an undrawn level-14 city without panicking"
        );
    }

    #[test]
    fn issue_471_round_order_sequencing_s15() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        let p2 = state.players[2].id.clone();
        // turn_order = [P2, P0, P1], proposer = P0 -> cyclic Round Order [P0, P1, P2].
        state.turn_order = vec![p2.clone(), p0.clone(), p1.clone()];
        state.current_player_index = 1;

        apply_propose(&mut state, 0, city_pos, &[2, 1], &[(0, 1), (2, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 2, true).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let order: Vec<PlayerId> = state
            .cooperative_assault
            .as_ref()
            .unwrap()
            .participants
            .iter()
            .map(|p| p.player_id.clone())
            .collect();
        assert_eq!(order, vec![p0.clone(), p1.clone(), p2.clone()]);

        let mut undo = UndoStack::new();
        for expected_idx in [0usize, 1, 2] {
            assert_eq!(active_cooperative_participant_idx(&state), Some(expected_idx));
            assert!(state.combat.is_none());
            state.players[expected_idx].move_points = 2;
            let enter_legal = crate::legal_actions::enumerate_legal_actions(&state, expected_idx);
            crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                expected_idx,
                &LegalAction::Move {
                    target: city_pos,
                    cost: 2,
                },
                enter_legal.epoch,
            )
            .unwrap();
            assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);
            {
                let combat = state.combat.as_mut().unwrap();
                combat.phase = CombatPhase::Attack;
                for e in &mut combat.enemies {
                    e.is_defeated = true;
                }
            }
            let end_legal = crate::legal_actions::enumerate_legal_actions(&state, expected_idx);
            crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                expected_idx,
                &LegalAction::EndCombatPhase,
                end_legal.epoch,
            )
            .unwrap();
            assert!(state.combat.is_none());
        }

        // After final participant completes, city is conquered and Step 8 runs [P0, P1, P2].
        assert!(state.cooperative_assault.is_none());
        assert!(state.map.hexes.get(&city_pos.key()).unwrap().site.as_ref().unwrap().is_conquered);
        let step8 = state.pending_cooperative_assault_end_turn.as_ref().unwrap();
        assert_eq!(step8.proposer_idx, 0);
        assert_eq!(step8.participant_order, vec![p0, p1, p2]);
    }

    #[test]
    fn issue_471_red_city_entry_cost_pre_move_healing_reveal_timing_and_rep() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        {
            let city_hex = state.map.hexes.get_mut(&city_pos.key()).unwrap();
            city_hex.terrain = Terrain::Wasteland;
            city_hex.tile_id = TileId::Core8RedCity;
            city_hex.site.as_mut().unwrap().city_color = Some(BasicManaColor::Red);
            for e in &mut city_hex.enemies {
                e.is_revealed = false;
            }
        }
        place_players_adjacent(&mut state, city_pos);
        state.players[0].reputation = 2;
        state.players[1].reputation = 3;
        state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
        state.players[1].healing_points = 1;

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let p0_tok = state.cooperative_assault.as_ref().unwrap().participants[0]
            .assigned_garrison_tokens[0]
            .clone();
        let p1_tok = state.cooperative_assault.as_ref().unwrap().participants[1]
            .assigned_garrison_tokens[0]
            .clone();

        // P0 enters Red City (Wasteland) for fixed 2 Move, clearing leftover Move and applying -1 Rep.
        state.players[0].move_points = 5;
        let mut undo = UndoStack::new();
        let p0_legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(
            p0_legal.actions.contains(&LegalAction::Move {
                target: city_pos,
                cost: 2,
            }),
            "Red City cooperative entry must cost fixed 2 Move"
        );
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Move {
                target: city_pos,
                cost: 2,
            },
            p0_legal.epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 0);
        assert_eq!(state.players[0].reputation, 1);

        // Reveal timing (FAQ S14): only P0's token is revealed; P1's remains face-down.
        let city_hex = state.map.hexes.get(&city_pos.key()).unwrap();
        assert!(city_hex.enemies.iter().find(|e| e.token_id == p0_tok).unwrap().is_revealed);
        assert!(!city_hex.enemies.iter().find(|e| e.token_id == p1_tok).unwrap().is_revealed);

        // Finish P0 combat.
        {
            let c = state.combat.as_mut().unwrap();
            c.phase = CombatPhase::Attack;
            for e in &mut c.enemies {
                e.is_defeated = true;
            }
        }
        let end_p0 = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            end_p0.epoch,
        )
        .unwrap();

        // P1 Pre-Move: P1's token is still unrevealed and P1 can play cards before entering.
        assert!(!state
            .map
            .hexes
            .get(&city_pos.key())
            .unwrap()
            .enemies
            .iter()
            .find(|e| e.token_id == p1_tok)
            .unwrap()
            .is_revealed);
        let p1_pre = crate::legal_actions::enumerate_legal_actions(&state, 1);
        assert!(p1_pre
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PlayCardBasic { .. })));

        // P1 moves in for 2 Move -> -1 Rep and P1's token now reveals.
        state.players[1].move_points = 2;
        let p1_move = crate::legal_actions::enumerate_legal_actions(&state, 1);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::Move {
                target: city_pos,
                cost: 2,
            },
            p1_move.epoch,
        )
        .unwrap();
        assert_eq!(state.players[1].reputation, 2);
        assert!(state
            .map
            .hexes
            .get(&city_pos.key())
            .unwrap()
            .enemies
            .iter()
            .find(|e| e.token_id == p1_tok)
            .unwrap()
            .is_revealed);
    }

    #[test]
    fn issue_471_voluntary_rampaging_s12_s14_does_not_pass_to_next_participant() {
        let city_pos = HexCoord::new(2, 0);
        let ramp_pos = city_pos.neighbors()[4];
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        {
            let city_hex = state.map.hexes.get_mut(&city_pos.key()).unwrap();
            for e in &mut city_hex.enemies {
                e.is_revealed = false;
            }
        }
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
        ramp_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        ramp_hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        state.map.hexes.insert(ramp_pos.key(), ramp_hex);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // P0 voluntarily challenges adjacent rampaging hex in Pre-Move.
        let mut undo = UndoStack::new();
        let pre = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(pre
            .actions
            .contains(&LegalAction::ChallengeRampaging { hex: ramp_pos }));
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChallengeRampaging { hex: ramp_pos },
            pre.epoch,
        )
        .unwrap();
        assert!(state.combat.is_none(), "Pre-Move challenge must not start combat");
        assert!(state
            .map
            .hexes
            .get(&city_pos.key())
            .unwrap()
            .enemies
            .iter()
            .all(|e| !e.is_revealed));

        // P0 enters city: rampaging enemy joins unfortified & not required for conquest.
        state.players[0].move_points = 2;
        let move_legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Move {
                target: city_pos,
                cost: 2,
            },
            move_legal.epoch,
        )
        .unwrap();
        {
            let combat = state.combat.as_mut().unwrap();
            assert_eq!(combat.enemies.len(), 2);
            let ramp_enemy = combat.enemies.iter().find(|e| !e.is_required_for_conquest).unwrap();
            let ramp_def = crate::combat_resolution::enemy_definition(ramp_enemy).unwrap();
            assert_eq!(
                crate::combat_resolution::enemy_fortification(
                    combat,
                    ramp_enemy,
                    ramp_def,
                    &state.active_modifiers,
                    Some(&state.players[0].id),
                ),
                crate::combat_resolution::Fortification::None
            );
            // Defeat ONLY the city defender, leave the rampaging enemy alive.
            combat.phase = CombatPhase::Attack;
            for e in &mut combat.enemies {
                if e.is_required_for_conquest {
                    e.is_defeated = true;
                }
            }
        }
        let end_p0 = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            end_p0.epoch,
        )
        .unwrap();

        // Surviving rampaging enemy stays on ramp_pos and does NOT join P1's assault.
        assert_eq!(state.map.hexes.get(&ramp_pos.key()).unwrap().enemies.len(), 1);
        state.players[1].move_points = 2;
        let p1_move = crate::legal_actions::enumerate_legal_actions(&state, 1);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::Move {
                target: city_pos,
                cost: 2,
            },
            p1_move.epoch,
        )
        .unwrap();
        assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 1);
        {
            let p1_id = state.players[1].id.clone();
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            let e_id = combat.enemies[0].instance_id.clone();
            combat.enemies[0].is_defeated = true;
            combat.defeat_order.push((e_id, p1_id));
        }
        let end_p1 = crate::legal_actions::enumerate_legal_actions(&state, 1);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::EndCombatPhase,
            end_p1.epoch,
        )
        .unwrap();
        assert!(
            state
                .map
                .hexes
                .get(&city_pos.key())
                .unwrap()
                .site
                .as_ref()
                .unwrap()
                .is_conquered,
            "City must still conquer even when surviving rampager remained"
        );
    }

    #[test]
    fn issue_471_conquest_failure_withdraws_all_and_skip_unaffordable_entry() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        let p0_origin = state.players[0].position.unwrap();
        let p1_origin = state.players[1].position.unwrap();

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        // Exhaust P1 after agreement so P1 hits the < 2 Move unaffordable-entry safeguard.
        state.players[1].hand.clear();
        state.players[1].move_points = 0;
        state.players[1].units.clear();
        state.players[1].skills.clear();
        let p0_tok = state.cooperative_assault.as_ref().unwrap().participants[0]
            .assigned_garrison_tokens[0]
            .clone();
        let p1_tok = state.cooperative_assault.as_ref().unwrap().participants[1]
            .assigned_garrison_tokens[0]
            .clone();

        // P0 enters and defeats their defender.
        state.players[0].move_points = 2;
        let mut undo = UndoStack::new();
        let p0_move = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Move {
                target: city_pos,
                cost: 2,
            },
            p0_move.epoch,
        )
        .unwrap();
        {
            let p0_id = state.players[0].id.clone();
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            let e_id = combat.enemies[0].instance_id.clone();
            combat.enemies[0].is_defeated = true;
            combat.defeat_order.push((e_id, p0_id));
        }
        let end_p0 = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            end_p0.epoch,
        )
        .unwrap();

        // P1 has < 2 Move and no other non-Undo actions -> EndTurn skip safeguard.
        let p1_pre = crate::legal_actions::enumerate_legal_actions(&state, 1);
        assert!(p1_pre.actions.contains(&LegalAction::EndTurn));
        let p1_end_result = crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::EndTurn,
            p1_pre.epoch,
        )
        .unwrap();

        let city_hex = state.map.hexes.get(&city_pos.key()).unwrap();
        assert!(!city_hex.site.as_ref().unwrap().is_conquered);
        assert_eq!(state.players[0].position, Some(p0_origin));
        assert_eq!(state.players[1].position, Some(p1_origin));
        assert!(!city_hex.enemies.iter().any(|e| e.token_id == p0_tok));
        assert!(city_hex.enemies.iter().any(|e| e.token_id == p1_tok));
        assert_eq!(city_hex.shield_tokens, vec![state.players[0].id.clone()]);

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p0_move_events = p1_end_result
            .events
            .iter()
            .filter(|ev| {
                matches!(
                    ev,
                    mk_types::events::GameEvent::PlayerMoved { player_id, from, to }
                        if *player_id == p0_id && *from == city_pos && *to == p0_origin
                )
            })
            .count();
        let p1_move_events = p1_end_result
            .events
            .iter()
            .filter(|ev| {
                matches!(
                    ev,
                    mk_types::events::GameEvent::PlayerMoved { player_id, .. }
                        if *player_id == p1_id
                )
            })
            .count();
        assert_eq!(
            p0_move_events, 1,
            "Failed final assault must emit PlayerMoved for withdrawn earlier participant P0"
        );
        assert_eq!(
            p1_move_events, 0,
            "Must not emit duplicate withdrawal PlayerMoved for P1 who never entered the city"
        );
    }

    #[test]
    fn issue_471_aoe_effects_and_skills_scoped_to_player_faces_enemy() {
        use mk_types::effect::{EffectCondition, ScalingFactor};

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        install_shared_assignments_combat(&mut state, city_pos);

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
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Block;
            for e in &mut combat.enemies {
                e.enemy_id = EnemyId::from(ENEMY_PROWLERS);
            }
        }

        // Verify live eligibility and PerEnemy scaling while P1's foreign enemy is still alive.
        let combat = state.combat.as_ref().unwrap();
        let curse_ids: Vec<_> = crate::skills::skills_complex::curse_eligible_enemies(&state, 0, combat)
            .map(|e| e.instance_id.as_str().to_string())
            .collect();
        assert_eq!(curse_ids, vec![p0_enemy_id.clone()]);

        let fl_ids: Vec<_> = crate::skills::skills_complex::forked_lightning_eligible_enemies(combat, p0_id.as_str(), &[])
            .map(|e| e.instance_id.as_str().to_string())
            .collect();
        assert_eq!(fl_ids, vec![p0_enemy_id.clone()]);

        let nv_ids: Vec<_> = crate::skills::skills_interactive::natures_vengeance_eligible_enemies(combat, p0_id.as_str())
            .map(|e| e.instance_id.as_str().to_string())
            .collect();
        assert_eq!(nv_ids, vec![p0_enemy_id.clone()]);

        assert_eq!(
            crate::effect_queue::evaluate_scaling_pub(&state, 0, &ScalingFactor::PerEnemy),
            1
        );

        // Now mark P1's enemy blocked & defeated to verify P0 doesn't count it.
        {
            let combat = state.combat.as_mut().unwrap();
            for e in &mut combat.enemies {
                if e.instance_id.as_str() != p0_enemy_id {
                    e.is_blocked = true;
                    e.is_defeated = true;
                }
            }
        }

        assert!(!crate::effect_queue::evaluate_condition_pub(
            &state,
            0,
            &EffectCondition::EnemyDefeatedThisCombat,
        ));
        assert_eq!(
            crate::effect_queue::evaluate_scaling_pub(&state, 0, &ScalingFactor::PerEnemyBlocked),
            0
        );
    }

    #[test]
    fn issue_471_client_state_projects_sequential_coop_fields() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let pre_view = crate::client_state::to_client_state(&state, &p0);
        let coop_view = pre_view.cooperative_assault.expect("pre-move coop state projected");
        assert_eq!(coop_view.city_coord, city_pos);
        assert_eq!(coop_view.participants, vec![p0.clone(), p1.clone()]);
        assert_eq!(coop_view.active_participant_id, Some(p0.clone()));
        assert_eq!(pre_view.current_player_id, p0);

        enter_coop_city_for_active(&mut state);
        let combat_view = crate::client_state::to_client_state(&state, &p1)
            .combat
            .expect("combat state projected");
        assert_eq!(
            combat_view.cooperative_participants,
            Some(vec![p0.clone(), p1])
        );
        assert_eq!(combat_view.active_cooperative_participant_id, Some(p0.clone()));
        assert!(combat_view
            .enemy_assignments
            .as_ref()
            .is_some_and(|m| m.contains_key(p0.as_str())));
    }

    #[test]
    fn issue_471_f2_pursuit_move_choice_keeps_invitee_turn_start_pending_stashed() {
        use mk_types::pending::{ActivePending, PendingPursuitMoveChoice, PendingTacticDecision};

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        let pursuer_from = HexCoord::new(5, 0);
        let pursuer_to = HexCoord::new(4, 0);
        state.map.hexes.insert(
            pursuer_from.key(),
            HexState {
                coord: pursuer_from,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies: arrayvec::ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.map.hexes.insert(
            pursuer_to.key(),
            HexState {
                coord: pursuer_to,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies: arrayvec::ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.pursuing_enemies.push(PursuingEnemy {
            id: 99,
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            color: EnemyColor::Green,
            target_player_id: state.players[1].id.clone(),
            coord: pursuer_from,
            is_flipped: false,
            rampaging_type: None,
            from_setup_tile: false,
        });

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Advance to P1's sequential combat window with a stashed ManaSteal and PursuitMoveChoice.
        let mut undo = UndoStack::new();
        enter_coop_city_for_active(&mut state);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            combat.enemies[0].is_defeated = true;
        }
        let end_p0 = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            end_p0.epoch,
        )
        .unwrap();
        enter_coop_city_for_active(&mut state);

        state.players[1].pending.stashed_turn_start_pending =
            Some(Box::new(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal)));
        state.players[1].pending.active = Some(ActivePending::PursuitMoveChoice(
            PendingPursuitMoveChoice {
                pursuer_id: 99,
                enemy_id: EnemyId::from(ENEMY_PROWLERS),
                from: pursuer_from,
                candidate_hexes: vec![pursuer_to],
                remaining_pursuer_ids: Vec::new(),
                resume_end_turn: false,
                deferred_action: None,
            },
        ));

        let choice_legal = crate::legal_actions::enumerate_legal_actions(&state, 1);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolvePursuitMove { target: pursuer_to },
            choice_legal.epoch,
        )
        .unwrap();

        assert!(
            state.players[1].pending.active.is_none(),
            "PursuitMoveChoice must not prematurely restore invitee's ManaSteal during coop combat"
        );
        assert!(matches!(
            state.players[1].pending.stashed_turn_start_pending.as_deref(),
            Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
        ));
    }

    #[test]
    fn issue_471_f3_adjacent_rampaging_does_not_suppress_skip_unaffordable_entry() {
        let city_pos = HexCoord::new(2, 0);
        let ramp_pos = city_pos.neighbors()[4];
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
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
        ramp_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        ramp_hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        state.map.hexes.insert(ramp_pos.key(), ramp_hex);

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Exhaust P0 with < 2 Move while adjacent to an unchallenged rampaging hex.
        state.players[0].hand.clear();
        state.players[0].move_points = 0;
        state.players[0].units.clear();
        state.players[0].skills.clear();

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.contains(&LegalAction::ChallengeRampaging { hex: ramp_pos }),
            "Optional voluntary rampaging challenge remains available"
        );
        assert!(
            legal.actions.contains(&LegalAction::EndTurn),
            "Exhausted participant with < 2 Move must still get EndTurn skip safeguard despite adjacent rampagers"
        );
    }

    #[test]
    fn issue_471_f4_pre_move_action_preserves_master_of_chaos_free_rotate() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        state.players[1].master_of_chaos_state = Some(MasterOfChaosState {
            position: ManaColor::Green,
            free_rotate_available: true,
        });

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let mut undo = UndoStack::new();
        enter_coop_city_for_active(&mut state);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            combat.enemies[0].is_defeated = true;
        }
        let end_p0 = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            end_p0.epoch,
        )
        .unwrap();

        // P1 plays March basic in Pre-Move -> free_rotate_available must stay true.
        let p1_legal = crate::legal_actions::enumerate_legal_actions(&state, 1);
        let play_march = p1_legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardBasic { .. }))
            .expect("P1 can play March in Pre-Move")
            .clone();
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &play_march,
            p1_legal.epoch,
        )
        .unwrap();

        assert!(
            state.players[1]
                .master_of_chaos_state
                .as_ref()
                .unwrap()
                .free_rotate_available,
            "Coop Pre-Move action must not clear Master of Chaos free_rotate_available"
        );
    }

    #[test]
    fn issue_471_f6_failed_city_entry_leaves_state_and_undo_clean() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        {
            let city_hex = state.map.hexes.get_mut(&city_pos.key()).unwrap();
            for e in &mut city_hex.enemies {
                e.is_revealed = false;
            }
        }
        state.players[0].move_points = 3;
        state.players[0].reputation = 2;
        let p0_origin = state.players[0].position;

        // Add a distant flipped pursuer targeting P0 so commit_pursuit_snapshot would mutate it.
        let pursuer_from = HexCoord::new(5, 0);
        let pursuer_mid = HexCoord::new(4, 0);
        for coord in [pursuer_from, pursuer_mid] {
            state.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::StartingA,
                    site: None,
                    rampaging_enemies: arrayvec::ArrayVec::new(),
                    enemies: arrayvec::ArrayVec::new(),
                    ruins_token: None,
                    shield_tokens: Vec::new(),
                },
            );
        }
        state.pursuing_enemies.push(PursuingEnemy {
            id: 77,
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            color: EnemyColor::Green,
            target_player_id: state.players[0].id.clone(),
            coord: pursuer_from,
            is_flipped: true,
            rampaging_type: None,
            from_setup_tile: false,
        });

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Corrupt assigned garrison tokens to simulate a fallible combat-entry error (empty list).
        state.cooperative_assault.as_mut().unwrap().participants[0]
            .assigned_garrison_tokens
            .clear();

        let mut undo = UndoStack::new();
        undo.save(&state);
        let err = apply_city_entry(&mut state, 0, city_pos, &mut undo);
        assert!(err.is_err(), "Empty assigned garrison must fail city entry");
        assert_eq!(state.players[0].move_points, 3);
        assert_eq!(state.players[0].position, p0_origin);
        assert_eq!(state.players[0].reputation, 2);
        assert!(!state.players[0].flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN));
        assert!(
            !state.players[0]
                .flags
                .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN),
            "Failed city entry must not commit PURSUIT_RESOLVED_THIS_TURN"
        );
        assert!(
            state.pursuing_enemies[0].is_flipped,
            "Failed city entry must not unflip distant pursuers"
        );
        assert!(!state.cooperative_assault.as_ref().unwrap().participants[0].entered);
        assert!(state
            .map
            .hexes
            .get(&city_pos.key())
            .unwrap()
            .enemies
            .iter()
            .all(|e| !e.is_revealed));
        assert!(undo.can_undo(), "Failed city entry must not commit an undo checkpoint");
    }

    #[test]
    fn issue_471_pre_move_emits_peaceful_moment_healing_only_when_flagged() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        let without_flag = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(!without_flag
            .actions
            .contains(&LegalAction::BeginPeacefulMomentHealing));

        state.players[0]
            .flags
            .insert(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
        let with_flag = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(with_flag
            .actions
            .contains(&LegalAction::BeginPeacefulMomentHealing));
    }

    #[test]
    fn issue_471_banner_fear_summons_defeat_if_blocked_and_spells_scoped() {
        use mk_data::cards::CARD_BANNER_OF_FEAR;
        use mk_data::enemies::ENEMY_ORC_SUMMONERS;
        use mk_types::effect::CardEffect;
        use mk_types::modifier::{
            ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };
        use mk_types::state::BannerAttachment;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        install_shared_assignments_combat(&mut state, city_pos);

        let p0_id = state.players[0].id.clone();
        let (p0_enemy_id, p1_enemy_id) = {
            let assignments = state
                .combat
                .as_ref()
                .unwrap()
                .enemy_assignments
                .as_ref()
                .unwrap();
            (
                assignments.get(p0_id.as_str()).unwrap()[0].clone(),
                assignments
                    .get(state.players[1].id.as_str())
                    .unwrap()[0]
                    .clone(),
            )
        };

        // 1. UseBannerFear rejects P1's unassigned enemy.
        let unit_id = mk_types::ids::UnitInstanceId::from("unit_0");
        state.players[0].units.push(PlayerUnit {
            instance_id: unit_id.clone(),
            unit_id: UnitId::from("peasants"),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FEAR),
            unit_instance_id: unit_id.clone(),
            is_used_this_round: false,
        });
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let fear_err = crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseBannerFear {
                unit_instance_id: unit_id,
                enemy_instance_id: CombatInstanceId::from(p1_enemy_id.as_str()),
                attack_index: 0,
            },
            epoch,
        )
        .unwrap_err();
        assert!(
            format!("{fear_err:?}").contains("not assigned to player"),
            "Expected UseBannerFear rejection for unassigned enemy, got: {fear_err:?}"
        );

        // 2. resolve_summons assigns newly summoned enemy to P0 and ignores P1's summoner.
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::RangedSiege;
            for e in &mut combat.enemies {
                e.enemy_id = EnemyId::from(ENEMY_ORC_SUMMONERS);
                e.is_blocked = false;
                e.is_defeated = false;
            }
        }
        state
            .enemy_tokens
            .brown_draw
            .push(EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)));
        let r_end = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            r_end.epoch,
        )
        .unwrap();
        {
            let combat = state.combat.as_ref().unwrap();
            assert_eq!(combat.phase, CombatPhase::Block);
            let summoned: Vec<_> = combat
                .enemies
                .iter()
                .filter(|e| e.summoned_by_instance_id.is_some())
                .collect();
            assert_eq!(summoned.len(), 1, "Only P0's summoner should summon");
            assert_eq!(
                summoned[0]
                    .summoned_by_instance_id
                    .as_ref()
                    .map(|id| id.as_str()),
                Some(p0_enemy_id.as_str())
            );
            let p0_assigned = combat
                .enemy_assignments
                .as_ref()
                .unwrap()
                .get(p0_id.as_str())
                .unwrap();
            assert!(
                p0_assigned.contains(&summoned[0].instance_id.as_str().to_string()),
                "Newly summoned enemy must be assigned to P0"
            );
        }

        // 3. DefeatIfBlocked does not defeat P1's unassigned enemy on Block -> AssignDamage.
        {
            let combat = state.combat.as_mut().unwrap();
            for e in &mut combat.enemies {
                if e.instance_id.as_str() == p1_enemy_id {
                    e.enemy_id = EnemyId::from(ENEMY_PROWLERS);
                    e.is_blocked = true;
                    e.attacks_blocked = vec![true];
                    e.is_defeated = false;
                }
            }
        }
        crate::modifiers::push_modifier(
            &mut state,
            0,
            "test_defeat_if_blocked",
            ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: p0_id.clone(),
            },
            ModifierDuration::Combat,
            ModifierScope::OneEnemy {
                enemy_id: p1_enemy_id.clone(),
            },
            ModifierEffect::DefeatIfBlocked,
        );
        let b_end = crate::legal_actions::enumerate_legal_actions(&state, 0);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndCombatPhase,
            b_end.epoch,
        )
        .unwrap();
        let p1_after_block = state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == p1_enemy_id)
            .unwrap();
        assert!(
            !p1_after_block.is_defeated,
            "DefeatIfBlocked must not defeat P1's unassigned enemy during P0's phase"
        );

        // 4. Disease, WingsOfNight, and PossessEnemy scope strictly to P0's enemy.
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Block;
            combat.enemies.retain(|e| {
                e.instance_id.as_str() == p0_enemy_id || e.instance_id.as_str() == p1_enemy_id
            });
            for e in &mut combat.enemies {
                e.enemy_id = EnemyId::from(ENEMY_PROWLERS);
                e.is_summoner_hidden = false;
                e.is_defeated = false;
                e.is_blocked = true;
                e.attacks_blocked = vec![true];
            }
        }
        let mut q_disease = crate::effect_queue::EffectQueue::new();
        q_disease.push(CardEffect::Disease, None);
        q_disease.drain(&mut state, 0);
        let disease_targets: Vec<_> = state
            .active_modifiers
            .iter()
            .filter_map(|m| match &m.scope {
                ModifierScope::OneEnemy { enemy_id }
                    if matches!(m.effect, ModifierEffect::EnemyStat { .. }) =>
                {
                    Some(enemy_id.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            disease_targets,
            vec![p0_enemy_id.clone()],
            "Disease must only apply to P0's blocked enemy"
        );

        // Reset blocked flags so skip-attack / Possess checks target unblocked enemies.
        for e in &mut state.combat.as_mut().unwrap().enemies {
            e.is_blocked = false;
            e.attacks_blocked.clear();
        }

        let won_ids = crate::effect_queue::skip_enemy_attack_eligible_enemies_pub(&state, 0);
        assert_eq!(won_ids, vec![p0_enemy_id.clone()]);

        let mut q_possess = crate::effect_queue::EffectQueue::new();
        q_possess.push(CardEffect::PossessEnemy, None);
        q_possess.drain(&mut state, 0);
        let possess_targets: Vec<_> = state
            .active_modifiers
            .iter()
            .filter_map(|m| match &m.scope {
                ModifierScope::OneEnemy { enemy_id }
                    if matches!(m.effect, ModifierEffect::EnemySkipAttack) =>
                {
                    Some(enemy_id.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            possess_targets,
            vec![p0_enemy_id],
            "PossessEnemy must auto-resolve strictly on P0's assigned enemy"
        );
    }

    #[test]
    fn propose_blocked_when_scenario_end_triggered() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.end_of_round_announced_by = None;
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(2);

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let proposals: Vec<_> = legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. }))
            .collect();
        assert!(
            proposals.is_empty(),
            "ProposeCooperativeAssault must not enumerate once scenario_end_triggered is true"
        );

        let res = apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]);
        assert!(
            res.is_err(),
            "apply_propose must reject cooperative assault initiation once scenario_end_triggered is true"
        );
    }

    #[test]
    fn propose_enumerates_non_empty_invitee_subsets_in_3p_game() {
        // Case A: 3 heroes adjacent to a 2-enemy city — cannot split 2 enemies among 3 players,
        // so subsets [1] and [2] must still be enumerated (excluding the third suitable hero).
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game_with_heroes(
            city_pos,
            2,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state, city_pos);

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let proposals: Vec<_> = legal
            .actions
            .iter()
            .filter_map(|a| match a {
                LegalAction::ProposeCooperativeAssault {
                    hex_coord,
                    invited_player_idxs,
                    distribution,
                } if *hex_coord == city_pos => {
                    Some((invited_player_idxs.clone(), distribution.clone()))
                }
                _ => None,
            })
            .collect();

        assert_eq!(
            proposals,
            vec![
                (vec![1], vec![(0, 1), (1, 1)]),
                (vec![2], vec![(0, 1), (2, 1)]),
            ],
            "3p around a 2-enemy city must enumerate valid 2-player subsets [1] and [2]"
        );

        // Applying an enumerated subset proposal via checked action pipeline succeeds.
        let mut undo = UndoStack::new();
        let first_action = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. }))
            .cloned()
            .expect("subset proposal must be present");
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &first_action,
            legal.epoch,
        )
        .expect("applying enumerated subset proposal must succeed");

        // Case B: 3 heroes adjacent to a 3-enemy city — subsets [1], [2], and [1, 2] must all
        // be enumerated in deterministic order so proposer may exclude any suitable hero.
        let mut state_3 = setup_coop_game_with_heroes(
            city_pos,
            3,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        );
        place_players_adjacent(&mut state_3, city_pos);

        let legal_3 = crate::legal_actions::enumerate_legal_actions(&state_3, 0);
        let invited_sets: Vec<Vec<usize>> = legal_3
            .actions
            .iter()
            .filter_map(|a| match a {
                LegalAction::ProposeCooperativeAssault {
                    hex_coord,
                    invited_player_idxs,
                    ..
                } if *hex_coord == city_pos => Some(invited_player_idxs.clone()),
                _ => None,
            })
            .collect();
        let mut unique_sets = Vec::new();
        for set in invited_sets {
            if !unique_sets.contains(&set) {
                unique_sets.push(set);
            }
        }
        assert_eq!(
            unique_sets,
            vec![vec![1], vec![2], vec![1, 2]],
            "3p around a 3-enemy city must enumerate all non-empty invitee subsets in deterministic order"
        );
    }

    fn advance_p0_coop_combat_to_p1_pre_move(state: &mut GameState, undo: &mut UndoStack) {
        enter_coop_city_for_active(state);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            combat.enemies[0].is_defeated = true;
        }
        let end_p0 = crate::legal_actions::enumerate_legal_actions_with_undo(state, 0, undo);
        crate::action_pipeline::apply_legal_action(
            state,
            undo,
            0,
            &LegalAction::EndCombatPhase,
            end_p0.epoch,
        )
        .unwrap();
        assert!(is_in_cooperative_pre_move(state, 1));
    }

    #[test]
    fn issue_1886_coop_pre_move_mana_search_proposer_and_invitee() {
        use mk_data::tactics::TACTIC_MANA_SEARCH;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Night;
        for player in &mut state.players {
            player.selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
            player.flags.remove(PlayerFlags::TACTIC_FLIPPED);
            player.move_points = 2;
        }
        for die in &mut state.source.dice {
            die.color = ManaColor::Blue;
            die.is_depleted = false;
            die.taken_by_player_id = None;
        }
        assert!(!state.source.dice.is_empty());

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        assert!(is_in_cooperative_pre_move(&state, 0));

        let mut undo = UndoStack::new();
        let p0_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            p0_legal.actions.contains(&LegalAction::InitiateManaSearch),
            "Proposer must be offered InitiateManaSearch in cooperative Pre-Move"
        );

        // Execute InitiateManaSearch and complete SubsetSelection -> returns cleanly to Pre-Move.
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::InitiateManaSearch,
            p0_legal.epoch,
        )
        .unwrap();
        let sel_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        let select_die = sel_legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetSelect { .. }))
            .cloned()
            .expect("ManaSearch must offer a die to select");
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &select_die,
            sel_legal.epoch,
        )
        .unwrap();
        let confirm_legal =
            crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SubsetConfirm,
            confirm_legal.epoch,
        )
        .unwrap();
        assert!(state.players[0].tactic_state.mana_search_used_this_turn);
        assert!(is_in_cooperative_pre_move(&state, 0));
        assert!(!state.players[0].pending.has_active());
        let p0_after = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!p0_after.actions.contains(&LegalAction::InitiateManaSearch));
        assert!(
            p0_after.actions.contains(&LegalAction::Move {
                target: city_pos,
                cost: 2,
            }),
            "Completing ManaSearch SubsetSelection must return cleanly to Pre-Move"
        );

        advance_p0_coop_combat_to_p1_pre_move(&mut state, &mut undo);
        let p1_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            p1_legal.actions.contains(&LegalAction::InitiateManaSearch),
            "Invitee must be offered InitiateManaSearch in cooperative Pre-Move"
        );
    }

    #[test]
    fn issue_1886_coop_pre_move_long_night_proposer_and_invitee() {
        use mk_data::tactics::TACTIC_LONG_NIGHT;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Night;
        for player in &mut state.players {
            player.selected_tactic = Some(TacticId::from(TACTIC_LONG_NIGHT));
            player.flags.remove(PlayerFlags::TACTIC_FLIPPED);
            player.hand = vec![CardId::from(CARD_MARCH)];
            player.deck.clear();
            player.discard = vec![
                CardId::from(CARD_MARCH),
                CardId::from(CARD_SWIFTNESS),
                CardId::from(CARD_MANA_DRAW),
                CardId::from(CARD_CHILL),
            ];
            player.move_points = 0;
        }

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        for player in &mut state.players {
            player.hand.clear();
        }
        assert!(is_in_cooperative_pre_move(&state, 0));

        let mut undo = UndoStack::new();
        let p0_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            p0_legal.actions.contains(&LegalAction::ActivateTactic),
            "Proposer must be offered Long Night in cooperative Pre-Move"
        );
        assert!(
            !p0_legal.actions.contains(&LegalAction::EndTurn),
            "Unaffordable EndTurn skip must not trigger while Long Night is available"
        );
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateTactic,
            p0_legal.epoch,
        )
        .unwrap();
        assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
        assert_eq!(state.players[0].deck.len(), 3);
        assert_eq!(state.players[0].discard.len(), 1);
        let p0_after = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!p0_after.actions.contains(&LegalAction::ActivateTactic));

        advance_p0_coop_combat_to_p1_pre_move(&mut state, &mut undo);
        let p1_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            p1_legal.actions.contains(&LegalAction::ActivateTactic),
            "Invitee must be offered Long Night in cooperative Pre-Move"
        );
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ActivateTactic,
            p1_legal.epoch,
        )
        .unwrap();
        assert!(state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
        assert_eq!(state.players[1].deck.len(), 3);
        assert_eq!(state.players[1].discard.len(), 1);
    }

    #[test]
    fn issue_1886_coop_pre_move_the_right_moment_proposer_only() {
        use mk_data::tactics::TACTIC_THE_RIGHT_MOMENT;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;
        state.end_of_round_announced_by = None;
        for player in &mut state.players {
            player.selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
            player.flags.remove(PlayerFlags::TACTIC_FLIPPED);
        }

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        assert!(is_in_cooperative_pre_move(&state, 0));

        let mut undo = UndoStack::new();
        let p0_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            p0_legal.actions.contains(&LegalAction::ActivateTactic),
            "Proposer must be offered The Right Moment in cooperative Pre-Move"
        );
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateTactic,
            p0_legal.epoch,
        )
        .unwrap();
        assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
        assert!(state.players[0].tactic_state.extra_turn_pending);

        advance_p0_coop_combat_to_p1_pre_move(&mut state, &mut undo);
        assert!(
            state.players[1]
                .flags
                .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
        );
        assert!(!state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
        let p1_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            !p1_legal.actions.contains(&LegalAction::ActivateTactic),
            "Invitee with flipped Round Order token must not be offered The Right Moment"
        );
        let err = crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ActivateTactic,
            p1_legal.epoch,
        );
        assert!(
            err.is_err(),
            "Direct ActivateTactic (The Right Moment) must be rejected for invitee with flipped token"
        );
        assert!(!state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
        assert!(!state.players[1].tactic_state.extra_turn_pending);
    }

    #[test]
    fn issue_1886_coop_pre_move_midnight_meditation_invitee_only_and_resumes() {
        use mk_data::tactics::TACTIC_MIDNIGHT_MEDITATION;

        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Night;
        for player in &mut state.players {
            player.selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
            player.flags.remove(PlayerFlags::TACTIC_FLIPPED);
            player.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
            player.deck = vec![CardId::from(CARD_MANA_DRAW), CardId::from(CARD_CHILL)];
            player.move_points = 2;
        }

        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        assert!(is_in_cooperative_pre_move(&state, 0));

        // Proposer stays blocked by agreement-set HAS_TAKEN_ACTION_THIS_TURN.
        assert!(
            state.players[0]
                .flags
                .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        );
        assert!(!state.players[0].flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN));
        let mut undo = UndoStack::new();
        let p0_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !p0_legal.actions.contains(&LegalAction::ActivateTactic),
            "Proposer must remain blocked from Midnight Meditation via HAS_TAKEN_ACTION_THIS_TURN"
        );

        advance_p0_coop_combat_to_p1_pre_move(&mut state, &mut undo);
        assert!(
            !state.players[1]
                .flags
                .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        );
        let p1_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            p1_legal.actions.contains(&LegalAction::ActivateTactic),
            "Invitee must be offered Midnight Meditation in cooperative Pre-Move"
        );

        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ActivateTactic,
            p1_legal.epoch,
        )
        .unwrap();
        assert!(state.players[1].flags.contains(PlayerFlags::TACTIC_FLIPPED));
        assert!(matches!(
            state.players[1].pending.active,
            Some(mk_types::pending::ActivePending::SubsetSelection(ref ss))
                if ss.kind == mk_types::pending::SubsetSelectionKind::MidnightMeditation
        ));

        let sel_legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SubsetSelect { index: 0 },
            sel_legal.epoch,
        )
        .unwrap();
        let confirm_legal =
            crate::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SubsetConfirm,
            confirm_legal.epoch,
        )
        .unwrap();

        assert!(!state.players[1].pending.has_active());
        assert_eq!(state.players[1].hand.len(), 2);
        assert_eq!(state.players[1].deck.len(), 2);
        assert!(is_in_cooperative_pre_move(&state, 1));
        let p1_after = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(!p1_after.actions.contains(&LegalAction::ActivateTactic));
        assert!(
            p1_after.actions.contains(&LegalAction::Move {
                target: city_pos,
                cost: 2,
            }),
            "Completing MidnightMeditation SubsetSelection must return cleanly to Pre-Move"
        );
    }

    #[test]
    fn issue_1883_proposer_and_invitee_can_play_move_cards_in_coop_city_pre_move() {
        let city_pos = HexCoord::new(2, 0);
        for (proposer, invitee) in [(0usize, 1usize), (1usize, 0usize)] {
            let mut state = setup_coop_game(city_pos, 2);
            place_players_adjacent(&mut state, city_pos);
            // Provide safe adjacent Plains hexes so Flight is genuinely legal before proposing.
            for idx in [proposer, invitee] {
                let origin = state.players[idx].position.unwrap();
                for neighbor in origin.neighbors() {
                    if neighbor != city_pos {
                        state.map.hexes.entry(neighbor.key()).or_insert(HexState {
                            coord: neighbor,
                            terrain: Terrain::Plains,
                            tile_id: TileId::StartingA,
                            site: None,
                            rampaging_enemies: arrayvec::ArrayVec::new(),
                            enemies: arrayvec::ArrayVec::new(),
                            ruins_token: None,
                            shield_tokens: Vec::new(),
                        });
                    }
                }
            }
            state.current_player_index = proposer as u32;
            state.source.dice.clear();
            for idx in [proposer, invitee] {
                state.players[idx].hand =
                    vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
                state.players[idx].crystals.green = 1;
                state.players[idx].crystals.blue = 1;
                state.players[idx].skills = vec![SkillId::from(SKILL_GOLDYX_FLIGHT)];
            }

            let before_legal = crate::legal_actions::enumerate_legal_actions(&state, proposer);
            assert!(
                before_legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_FLIGHT
                )),
                "Flight must be legal before proposing (initiative {proposer})"
            );

            let mut undo = UndoStack::new();
            apply_propose(
                &mut state,
                proposer,
                city_pos,
                &[invitee],
                &[(proposer, 1), (invitee, 1)],
            )
            .unwrap();
            apply_respond(&mut state, invitee, true).unwrap();
            assert!(state.players[proposer]
                .flags
                .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
            assert!(is_in_cooperative_pre_move(&state, proposer));

            // Proposer: Basic & Powered March/Stamina offered, Flight blocked.
            let p_legal = crate::legal_actions::enumerate_legal_actions_with_undo(
                &state, proposer, &undo,
            );
            assert!(
                !p_legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_GOLDYX_FLIGHT
                )),
                "Flight must stay blocked in Pre-Move (initiative {proposer})"
            );
            let march_basic = p_legal.actions.iter().find(|a| matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
            )).cloned().expect("Proposer must be offered Basic March in Pre-Move");
            let march_powered = p_legal.actions.iter().find(|a| matches!(
                a,
                LegalAction::PlayCardPowered { hand_index: 0, card_id, .. } if card_id.as_str() == CARD_MARCH
            )).cloned().expect("Proposer must be offered Powered March in Pre-Move");
            assert!(
                p_legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::PlayCardBasic { hand_index: 1, card_id } if card_id.as_str() == CARD_STAMINA
                )),
                "Proposer must be offered Basic Stamina in Pre-Move (initiative {proposer})"
            );
            assert!(
                p_legal.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::PlayCardPowered { hand_index: 1, card_id, .. } if card_id.as_str() == CARD_STAMINA
                )),
                "Proposer must be offered Powered Stamina in Pre-Move (initiative {proposer})"
            );

            // Execute Basic on initiative 0, Powered on initiative 1.
            let (chosen, expected_move) = if proposer == 0 {
                (march_basic, 2)
            } else {
                (march_powered, 4)
            };
            crate::action_pipeline::apply_checked_action(
                &mut state,
                &mut undo,
                proposer,
                &chosen,
                p_legal.epoch,
            )
            .expect("Executing Move card in Pre-Move must succeed");
            assert_eq!(state.players[proposer].move_points, expected_move);

            let p_after = crate::legal_actions::enumerate_legal_actions_with_undo(
                &state, proposer, &undo,
            );
            assert!(
                p_after.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::Move { target, cost } if *target == city_pos && *cost == 2
                )),
                "Proposer must be able to enter city for 2 Move (initiative {proposer})"
            );

            // Enter city and advance through proposer's combat leg to reach invitee's Pre-Move.
            crate::action_pipeline::apply_checked_action(
                &mut state,
                &mut undo,
                proposer,
                &LegalAction::Move {
                    target: city_pos,
                    cost: 2,
                },
                p_after.epoch,
            )
            .expect("Proposer city entry must succeed");
            while state.combat.is_some() {
                let epoch = state.action_epoch;
                crate::action_pipeline::apply_legal_action(
                    &mut state,
                    &mut undo,
                    proposer,
                    &LegalAction::EndCombatPhase,
                    epoch,
                )
                .unwrap();
            }
            assert!(is_in_cooperative_pre_move(&state, invitee));

            // Invitee: Basic & Powered March/Stamina offered and executable.
            let i_legal =
                crate::legal_actions::enumerate_legal_actions_with_undo(&state, invitee, &undo);
            let i_march_basic = i_legal.actions.iter().find(|a| matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
            )).cloned().expect("Invitee must be offered Basic March in Pre-Move");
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

            crate::action_pipeline::apply_checked_action(
                &mut state,
                &mut undo,
                invitee,
                &i_march_basic,
                i_legal.epoch,
            )
            .expect("Invitee executing Basic March in Pre-Move must succeed");
            assert_eq!(state.players[invitee].move_points, 2);
            let i_after =
                crate::legal_actions::enumerate_legal_actions_with_undo(&state, invitee, &undo);
            assert!(i_after.actions.iter().any(|a| matches!(
                a,
                LegalAction::Move { target, cost } if *target == city_pos && *cost == 2
            )));
        }
    }

    #[test]
    fn issue_1883_coop_city_pre_move_keeps_move_and_sideways_after_pursuit() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
        state.players[0].crystals.green = 1;
        state.players[0]
            .flags
            .insert(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);

        let mut undo = UndoStack::new();
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();
        assert!(is_in_cooperative_pre_move(&state, 0));

        let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
        )));
        assert!(legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { hand_index: 0, card_id, .. } if card_id.as_str() == CARD_MARCH
        )));
        let sideways_move = legal.actions.iter().find(|a| matches!(
            a,
            LegalAction::PlayCardSideways {
                hand_index: 1,
                card_id,
                sideways_as: SidewaysAs::Move,
            } if card_id.as_str() == CARD_SWIFTNESS
        )).cloned().expect("Sideways Move must stay legal in Pre-Move after Pursuit resolved");

        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &sideways_move,
            legal.epoch,
        )
        .expect("Sideways Move in Pre-Move after Pursuit must execute");
        assert_eq!(state.players[0].move_points, 1);
    }

    fn install_glade_at(state: &mut GameState, coord: HexCoord) {
        let hex = HexState {
            coord,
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
        };
        state.map.hexes.insert(coord.key(), hex);
    }

    fn install_mana_claim_sustained(
        state: &mut GameState,
        player_idx: usize,
        color: BasicManaColor,
    ) {
        let player_id = state.players[player_idx].id.clone();
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("test_mana_claim_sustained"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_MANA_CLAIM),
                player_id: player_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Round,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::ManaClaimSustained {
                color,
                claimed_die_id: mk_types::ids::SourceDieId::from("test_claimed_die"),
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });
    }

    fn configure_invitee_turn_start_fixtures(state: &mut GameState, invitee_idx: usize) {
        let invitee_pos = state.players[invitee_idx].position.unwrap();
        install_glade_at(state, invitee_pos);
        install_mana_claim_sustained(state, invitee_idx, BasicManaColor::Blue);
        let invitee = &mut state.players[invitee_idx];
        invitee.pure_mana.clear();
        invitee.selected_tactic = Some(TacticId::from(mk_data::tactics::TACTIC_SPARING_POWER));
        invitee
            .flags
            .remove(PlayerFlags::TACTIC_FLIPPED | PlayerFlags::SPARING_POWER_USED_THIS_TURN);
        invitee.deck = vec![CardId::from(CARD_MARCH)];
        invitee.pending.active = Some(mk_types::pending::ActivePending::TacticDecision(
            mk_types::pending::PendingTacticDecision::ManaSteal,
        ));
        invitee.pending.stashed_turn_start_pending = None;
    }

    fn assert_invitee_received_turn_start_effects(
        state: &GameState,
        invitee_idx: usize,
        proposer_idx: usize,
        initial_turn_number: u32,
    ) {
        assert_eq!(state.turn_number, initial_turn_number + 1);
        assert!(state.players[proposer_idx].pure_mana.is_empty());
        assert!(
            !state.players[proposer_idx]
                .flags
                .contains(PlayerFlags::TOOK_TURN_IN_ADVANCE)
        );
        let invitee = &state.players[invitee_idx];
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
            Some(mk_types::pending::ActivePending::TacticDecision(
                mk_types::pending::PendingTacticDecision::SparingPower
            ))
        ));
        assert!(invitee
            .flags
            .contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));
        assert!(matches!(
            invitee.pending.stashed_turn_start_pending.as_deref(),
            Some(mk_types::pending::ActivePending::TacticDecision(
                mk_types::pending::PendingTacticDecision::ManaSteal
            ))
        ));
    }

    #[test]
    fn coop_city_assault_invitee_receives_turn_start_effects_after_combat_normal_and_reversed() {
        for (proposer_idx, invitee_idx, order) in [(0usize, 1usize, [0, 1]), (1usize, 0usize, [1, 0])]
        {
            let city_pos = HexCoord::new(2, 0);
            let mut state = setup_coop_game(city_pos, 2);
            place_players_adjacent(&mut state, city_pos);
            state.time_of_day = TimeOfDay::Day;
            state.turn_order = order
                .iter()
                .map(|&idx| state.players[idx].id.clone())
                .collect();
            state.current_player_index = 0;

            let proposer_pos = state.players[proposer_idx].position.unwrap();
            install_glade_at(&mut state, proposer_pos);
            state.players[proposer_idx].pure_mana.clear();
            configure_invitee_turn_start_fixtures(&mut state, invitee_idx);

            let initial_turn = state.turn_number;
            apply_propose(
                &mut state,
                proposer_idx,
                city_pos,
                &[invitee_idx],
                &[(proposer_idx, 1), (invitee_idx, 1)],
            )
            .unwrap();
            apply_respond(&mut state, invitee_idx, true).unwrap();
            assert_eq!(state.turn_number, initial_turn);
            assert!(state.players[proposer_idx].pure_mana.is_empty());

            // Proposer enters city and ends combat, handing Pre-Move to the invitee.
            let mut undo = UndoStack::new();
            state.players[proposer_idx].move_points = 2;
            let enter_action = LegalAction::Move {
                target: city_pos,
                cost: 2,
            };
            let epoch = state.action_epoch;
            crate::action_pipeline::apply_checked_action(
                &mut state,
                &mut undo,
                proposer_idx,
                &enter_action,
                epoch,
            )
            .unwrap();
            while state.combat.is_some() {
                let epoch = state.action_epoch;
                crate::action_pipeline::apply_checked_action(
                    &mut state,
                    &mut undo,
                    proposer_idx,
                    &LegalAction::EndCombatPhase,
                    epoch,
                )
                .unwrap();
            }

            assert_invitee_received_turn_start_effects(
                &state,
                invitee_idx,
                proposer_idx,
                initial_turn,
            );

            // Resolving Sparing Power resumes cooperative Pre-Move while keeping ManaSteal stashed.
            let epoch = state.action_epoch;
            crate::action_pipeline::apply_checked_action(
                &mut state,
                &mut undo,
                invitee_idx,
                &LegalAction::ResolveTacticDecision {
                    data: mk_types::legal_action::TacticDecisionData::SparingPowerStash,
                },
                epoch,
            )
            .unwrap();
            assert_eq!(state.players[invitee_idx].tactic_state.sparing_power_stored.len(), 1);
            assert!(state.players[invitee_idx].pending.active.is_none());
            assert!(matches!(
                state.players[invitee_idx]
                    .pending
                    .stashed_turn_start_pending
                    .as_deref(),
                Some(mk_types::pending::ActivePending::TacticDecision(
                    mk_types::pending::PendingTacticDecision::ManaSteal
                ))
            ));
            state.players[invitee_idx].move_points = 2;
            let invitee_legal = crate::legal_actions::enumerate_legal_actions(&state, invitee_idx);
            assert!(invitee_legal.actions.contains(&LegalAction::Move {
                target: city_pos,
                cost: 2,
            }));
        }
    }

    #[test]
    fn coop_city_assault_invitee_receives_turn_start_effects_after_skip_unaffordable_entry() {
        let city_pos = HexCoord::new(2, 0);
        let mut state = setup_coop_game(city_pos, 2);
        place_players_adjacent(&mut state, city_pos);
        state.time_of_day = TimeOfDay::Day;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;

        let p0_pos = state.players[0].position.unwrap();
        install_glade_at(&mut state, p0_pos);
        state.players[0].pure_mana.clear();
        configure_invitee_turn_start_fixtures(&mut state, 1);

        let initial_turn = state.turn_number;
        apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)]).unwrap();
        apply_respond(&mut state, 1, true).unwrap();

        // Exhaust proposer so EndTurn runs cooperative_assault::skip_unaffordable_entry.
        state.players[0].hand.clear();
        state.players[0].move_points = 0;
        state.players[0].units.clear();
        state.players[0].skills.clear();

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndTurn,
            epoch,
        )
        .unwrap();

        assert_invitee_received_turn_start_effects(&state, 1, 0, initial_turn);
    }
}
