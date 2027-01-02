//! Volkare Cooperative Combat — Assault & Defense (#491).
//!
//! Coordinates multiplayer cooperative battles against General Volkare:
//! - Splits Volkare's army into Elite (White/Red) and Common (Gray/Green) pools.
//! - Players agree on `(elite_count, common_count)` per participant (0-token opt-outs
//!   allowed in Defense only).
//! - Shuffles each pool independently via `state.rng`, reveals all tokens, and rolls
//!   Volkare's mana die once (`shared_die_color`).
//! - Executes each participant's combat leg sequentially in cyclic Round Order while
//!   holding Source dice until Step 8 / post-defense cleanup.

use std::collections::{BTreeMap, BTreeSet};

use mk_data::cards::CARD_WOUND;
use mk_types::enums::{EnemyColor, RoundPhase};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{EnemyTokenId, PlayerId};
use mk_types::legal_action::VolkareAttackDecision;
use mk_types::pending::{ActivePending, PendingVolkareAttackChoice};
use mk_types::state::{
    GameState, HexEnemy, PendingVolkareCoopState, PlayerFlags, VolkareArmyState, VolkareCombatOutcome,
    VolkareCoopDistributionEntry, VolkareCoopMode, VolkareCoopOutcome, VolkareCoopParticipant,
    VolkareCoopParticipantOutcome, VolkareCoopPhase,
};

use crate::action_result::ApplyError;
use crate::cooperative_assault::{is_adjacent, round_order_participants, validate_invitee};
use crate::end_turn::EndTurnResult;
use crate::undo::UndoStack;
use crate::volkare::{VolkareAttackError, VolkareTurnOutcome};

/// Maximum number of distribution proposals enumerated per invitee group to prevent
/// action-space explosion on high-level scaled Volkare armies (`level = 36..=50`).
pub const MAX_ENUMERATED_DISTRIBUTIONS: usize = 128;

/// Options for initiating a scenario-driven Cooperative Defense against Volkare (`#506`, `#508`).
#[derive(Debug, Clone)]
pub struct VolkareCoopDefenseOptions {
    pub defender_player_idxs: Vec<usize>,
    pub combat_hex_coord: HexCoord,
}

/// Partition Volkare's army tokens into `(elite, common)`:
/// - Elite: `White | Red`
/// - Common: `Gray | Green`
pub fn split_volkare_army_by_group(tokens: &[HexEnemy]) -> (Vec<EnemyTokenId>, Vec<EnemyTokenId>) {
    let mut elite = Vec::new();
    let mut common = Vec::new();
    for token in tokens {
        match token.color {
            // Brown/Violet do not appear in Volkare's Clix army; retain them as elite
            // rather than silently dropping tokens if a custom scenario recruits them.
            EnemyColor::White | EnemyColor::Red | EnemyColor::Brown | EnemyColor::Violet => {
                elite.push(token.token_id.clone());
            }
            EnemyColor::Gray | EnemyColor::Green => common.push(token.token_id.clone()),
        }
    }
    (elite, common)
}

/// Current Volkare army `(elite_total, common_total)` counts.
pub(crate) fn volkare_army_group_totals(state: &GameState) -> Result<(u32, u32), ApplyError> {
    let army = state
        .volkare
        .as_ref()
        .filter(|v| !v.is_defeated)
        .and_then(|v| v.army.as_ref())
        .filter(|a| !a.is_defeated())
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: no active Volkare army".into()))?;
    let (elite, common) = split_volkare_army_by_group(&army.tokens);
    Ok((elite.len() as u32, common.len() as u32))
}

/// Generate valid `(elite_count, common_count)` distributions for `participant_idxs`.
///
/// Emits every valid composition when the total count is `<= MAX_ENUMERATED_DISTRIBUTIONS`;
/// otherwise emits up to `MAX_ENUMERATED_DISTRIBUTIONS` deterministic representative splits.
/// `apply_propose_volkare_coop` validates any mathematically valid split regardless of cap.
pub fn generate_volkare_distributions(
    participant_idxs: &[usize],
    elite_total: u32,
    common_total: u32,
    allow_zero_participants: bool,
) -> Vec<Vec<VolkareCoopDistributionEntry>> {
    let n = participant_idxs.len();
    if n == 0 {
        return Vec::new();
    }
    let total = elite_total.saturating_add(common_total);
    if total == 0 {
        return Vec::new();
    }
    if !allow_zero_participants && total < n as u32 {
        return Vec::new();
    }

    let mut elite_buf = vec![0u32; n];
    let mut common_buf = vec![0u32; n];
    let mut exact = Vec::new();
    let mut overflowed = false;

    enumerate_group_splits(elite_total, 0, &mut elite_buf, &mut |elites| {
        if overflowed {
            return;
        }
        enumerate_group_splits(common_total, 0, &mut common_buf, &mut |commons| {
            if overflowed {
                return;
            }
            let valid = if allow_zero_participants {
                elites
                    .iter()
                    .zip(commons.iter())
                    .any(|(&e, &c)| e + c >= 1)
            } else {
                elites
                    .iter()
                    .zip(commons.iter())
                    .all(|(&e, &c)| e + c >= 1)
            };
            if !valid {
                return;
            }
            if exact.len() >= MAX_ENUMERATED_DISTRIBUTIONS {
                overflowed = true;
                return;
            }
            exact.push(build_distribution_entries(participant_idxs, elites, commons));
        });
    });

    if !overflowed {
        return exact;
    }

    build_representative_distributions(
        participant_idxs,
        elite_total,
        common_total,
        allow_zero_participants,
    )
}

fn enumerate_group_splits(
    remaining: u32,
    idx: usize,
    counts: &mut [u32],
    emit: &mut impl FnMut(&[u32]),
) {
    let last = counts.len() - 1;
    if idx == last {
        counts[last] = remaining;
        emit(counts);
        counts[last] = 0;
        return;
    }
    for amount in 0..=remaining {
        counts[idx] = amount;
        enumerate_group_splits(remaining - amount, idx + 1, counts, emit);
    }
    counts[idx] = 0;
}

fn build_distribution_entries(
    participant_idxs: &[usize],
    elites: &[u32],
    commons: &[u32],
) -> Vec<VolkareCoopDistributionEntry> {
    participant_idxs
        .iter()
        .enumerate()
        .map(|(i, &player_idx)| VolkareCoopDistributionEntry {
            player_idx,
            elite_count: elites[i],
            common_count: commons[i],
        })
        .collect()
}

fn is_valid_split(elites: &[u32], commons: &[u32], allow_zero: bool) -> bool {
    if allow_zero {
        elites.iter().zip(commons.iter()).any(|(&e, &c)| e + c >= 1)
    } else {
        elites.iter().zip(commons.iter()).all(|(&e, &c)| e + c >= 1)
    }
}

fn even_split_rotated(total: u32, n: usize, start: usize) -> Vec<u32> {
    let base = total / n as u32;
    let rem = (total % n as u32) as usize;
    let mut out = vec![base; n];
    for i in 0..rem {
        out[(start + i) % n] += 1;
    }
    out
}

fn build_representative_distributions(
    participant_idxs: &[usize],
    elite_total: u32,
    common_total: u32,
    allow_zero_participants: bool,
) -> Vec<Vec<VolkareCoopDistributionEntry>> {
    let n = participant_idxs.len();
    let mut seen: BTreeSet<Vec<(u32, u32)>> = BTreeSet::new();
    let mut push_if_valid = |elites: Vec<u32>, commons: Vec<u32>| {
        if seen.len() >= MAX_ENUMERATED_DISTRIBUTIONS {
            return;
        }
        if elites.iter().sum::<u32>() != elite_total
            || commons.iter().sum::<u32>() != common_total
        {
            return;
        }
        if !is_valid_split(&elites, &commons, allow_zero_participants) {
            return;
        }
        let key: Vec<(u32, u32)> = elites.into_iter().zip(commons).collect();
        seen.insert(key);
    };

    // 1. Even splits with rotated remainders.
    for er in 0..n {
        for cr in 0..n {
            push_if_valid(
                even_split_rotated(elite_total, n, er),
                even_split_rotated(common_total, n, cr),
            );
        }
    }

    // 2. Concentrated / skewed splits (one player takes all of a group).
    let base_elite = even_split_rotated(elite_total, n, 0);
    let base_common = even_split_rotated(common_total, n, 0);
    for focus in 0..n {
        let mut all_elite = vec![0u32; n];
        all_elite[focus] = elite_total;
        let mut all_common = vec![0u32; n];
        all_common[focus] = common_total;
        push_if_valid(all_elite.clone(), all_common.clone());
        push_if_valid(all_elite.clone(), base_common.clone());
        push_if_valid(base_elite.clone(), all_common.clone());

        // Opposite-role splits: focus takes elite, neighbor takes common.
        let other = (focus + 1) % n;
        let mut other_common = vec![0u32; n];
        other_common[other] = common_total;
        push_if_valid(all_elite, other_common);

        // Minimum-1 skew for Assault where focus takes the rest.
        if !allow_zero_participants && n >= 2 {
            let mut e_min = vec![0u32; n];
            let mut c_min = vec![0u32; n];
            let mut e_rem = elite_total;
            let mut c_rem = common_total;
            for i in 0..n {
                if i == focus {
                    continue;
                }
                if c_rem > 0 {
                    c_min[i] = 1;
                    c_rem -= 1;
                } else if e_rem > 0 {
                    e_min[i] = 1;
                    e_rem -= 1;
                }
            }
            e_min[focus] = e_rem;
            c_min[focus] = c_rem;
            push_if_valid(e_min, c_min);
        }
    }

    // 3. Single-step +/-1 transfers around the even split.
    for from in 0..n {
        for to in 0..n {
            if from == to {
                continue;
            }
            if base_elite[from] > 0 {
                let mut e = base_elite.clone();
                e[from] -= 1;
                e[to] += 1;
                push_if_valid(e, base_common.clone());
            }
            if base_common[from] > 0 {
                let mut c = base_common.clone();
                c[from] -= 1;
                c[to] += 1;
                push_if_valid(base_elite.clone(), c);
            }
        }
    }

    seen.into_iter()
        .map(|pairs| {
            participant_idxs
                .iter()
                .zip(pairs)
                .map(|(&player_idx, (elite_count, common_count))| {
                    VolkareCoopDistributionEntry {
                        player_idx,
                        elite_count,
                        common_count,
                    }
                })
                .collect()
        })
        .collect()
}

/// Initiate a scenario-driven Cooperative Defense against Volkare (`#506`, `#508`).
///
/// The earliest defending player in cyclic Round Order after Volkare becomes the
/// coordinator (`proposer_idx`).
pub fn initiate_volkare_cooperative_defense(
    state: &mut GameState,
    options: VolkareCoopDefenseOptions,
) -> Result<(), VolkareAttackError> {
    if state.pending_volkare_attack.is_some() || state.pending_volkare_coop.is_some() {
        return Err(VolkareAttackError::AttackAlreadyPending);
    }
    if state.combat.is_some() {
        return Err(VolkareAttackError::CombatAlreadyActive);
    }
    let Some(volkare) = state.volkare.as_ref() else {
        return Err(VolkareAttackError::NoVolkare);
    };
    if volkare.is_defeated {
        return Err(VolkareAttackError::Defeated);
    }
    if volkare.army.as_ref().is_none_or(VolkareArmyState::is_defeated) {
        return Err(VolkareAttackError::NoTroops);
    }
    if options.defender_player_idxs.len() < 2 {
        return Err(VolkareAttackError::InvalidPlayer);
    }
    let mut unique = BTreeSet::new();
    for &idx in &options.defender_player_idxs {
        if idx >= state.players.len() || !unique.insert(idx) {
            return Err(VolkareAttackError::InvalidPlayer);
        }
    }

    let start_turn_idx =
        (crate::volkare::volkare_turn_order_idx(state) + 1) % state.turn_order.len().max(1);
    let defender_ids: BTreeSet<PlayerId> = options
        .defender_player_idxs
        .iter()
        .map(|&idx| state.players[idx].id.clone())
        .collect();
    let eligible_defender_idxs: Vec<usize> =
        round_order_participants(state, start_turn_idx, |id| defender_ids.contains(id)).collect();
    if eligible_defender_idxs.len() < 2 {
        return Err(VolkareAttackError::InvalidPlayer);
    }

    let proposer_idx = eligible_defender_idxs[0];
    state.pending_volkare_coop = Some(PendingVolkareCoopState {
        mode: VolkareCoopMode::Defense,
        phase: VolkareCoopPhase::Proposing,
        volkare_coord: options.combat_hex_coord,
        proposer_idx,
        eligible_defender_idxs,
        invited_player_idxs: Vec::new(),
        distribution: Vec::new(),
        accepted_player_idxs: Vec::new(),
        shared_die_color: None,
        participants: Vec::new(),
        active_participant_idx: 0,
        claimed_provoked_hexes: Vec::new(),
    });
    Ok(())
}

/// Active player owning the current Volkare cooperative phase during `PlayerTurns`.
///
/// Returns `None` during `AwaitingResponses` (handled by `next_volkare_coop_responder_idx`
/// and the modal proposal gate).
pub(crate) fn volkare_coop_active_player_idx(state: &GameState) -> Option<usize> {
    if state.round_phase != RoundPhase::PlayerTurns {
        return None;
    }
    let coop = state.pending_volkare_coop.as_ref()?;
    match coop.phase {
        VolkareCoopPhase::Proposing => Some(coop.proposer_idx),
        VolkareCoopPhase::AwaitingResponses => None,
        VolkareCoopPhase::AwaitingAttention
        | VolkareCoopPhase::PreMove
        | VolkareCoopPhase::InCombat => coop
            .participants
            .get(coop.active_participant_idx)
            .map(|p| p.player_idx),
    }
}

/// First invited player who has not yet accepted a pending Volkare cooperative proposal.
pub(crate) fn next_volkare_coop_responder_idx(state: &GameState) -> Option<usize> {
    if state.round_phase != RoundPhase::PlayerTurns {
        return None;
    }
    let coop = state.pending_volkare_coop.as_ref()?;
    if coop.phase != VolkareCoopPhase::AwaitingResponses {
        return None;
    }
    coop.invited_player_idxs
        .iter()
        .copied()
        .find(|&idx| idx < state.players.len() && !coop.accepted_player_idxs.contains(&idx))
}

/// Whether `player_idx` is an invited non-respondent in a pending Volkare cooperative proposal.
pub(crate) fn is_pending_responder(coop: &PendingVolkareCoopState, player_idx: usize) -> bool {
    coop.phase == VolkareCoopPhase::AwaitingResponses
        && coop.invited_player_idxs.contains(&player_idx)
        && !coop.accepted_player_idxs.contains(&player_idx)
}

/// Whether `player_idx` is currently in a Volkare Cooperative Assault Pre-Move window.
pub(crate) fn is_in_pre_move(state: &GameState, player_idx: usize) -> bool {
    state.combat.is_none()
        && state.pending_volkare_coop.as_ref().is_some_and(|coop| {
            coop.mode == VolkareCoopMode::Assault
                && coop.phase == VolkareCoopPhase::PreMove
                && coop
                    .participants
                    .get(coop.active_participant_idx)
                    .is_some_and(|p| p.player_idx == player_idx)
        })
}

/// Move cost for the active participant to enter Volkare's hex from their `assault_origin`.
pub(crate) fn entry_move_cost(
    state: &GameState,
    player_idx: usize,
    coop: &PendingVolkareCoopState,
) -> u32 {
    coop.participants
        .get(coop.active_participant_idx)
        .and_then(|p| p.assault_origin)
        .and_then(|origin| {
            crate::movement::evaluate_move_step(state, player_idx, origin, coop.volkare_coord).cost
        })
        .unwrap_or(u32::MAX)
}

/// True when `player_idx` holds at least one non-Wound card in hand.
pub(crate) fn has_non_wound_cards(state: &GameState, player_idx: usize) -> bool {
    state
        .players
        .get(player_idx)
        .is_some_and(|p| p.hand.iter().any(|c| c.as_str() != CARD_WOUND))
}

/// Validate and apply a `ProposeVolkareCoop` action (Assault initiation or Defense split).
pub fn apply_propose_volkare_coop(
    state: &mut GameState,
    player_idx: usize,
    invited_player_idxs: &[usize],
    distribution: &[VolkareCoopDistributionEntry],
    undo_stack: &mut UndoStack,
) -> Result<(), ApplyError> {
    let (elite_total, common_total) = volkare_army_group_totals(state)?;

    if let Some(coop) = state.pending_volkare_coop.as_ref() {
        // Defense coordinator proposing a split.
        if coop.mode != VolkareCoopMode::Defense || coop.phase != VolkareCoopPhase::Proposing {
            return Err(ApplyError::InternalError(
                "VolkareCoop: proposal already pending".into(),
            ));
        }
        if player_idx != coop.proposer_idx {
            return Err(ApplyError::InternalError(
                "VolkareCoop: only Defense coordinator may propose".into(),
            ));
        }
        let eligible = coop.eligible_defender_idxs.clone();
        validate_distribution(
            &eligible,
            distribution,
            elite_total,
            common_total,
            true,
        )?;
        let expected_invitees: BTreeSet<usize> = distribution
            .iter()
            .filter(|e| e.player_idx != player_idx && e.elite_count + e.common_count >= 1)
            .map(|e| e.player_idx)
            .collect();
        let actual_invitees: BTreeSet<usize> = invited_player_idxs.iter().copied().collect();
        if actual_invitees.len() != invited_player_idxs.len() || actual_invitees != expected_invitees
        {
            return Err(ApplyError::InternalError(
                "VolkareCoop: Defense invitees must match non-proposer defenders with >= 1 token"
                    .into(),
            ));
        }
        let coop_mut = state
            .pending_volkare_coop
            .as_mut()
            .expect("verified pending_volkare_coop");
        coop_mut.invited_player_idxs = invited_player_idxs.to_vec();
        coop_mut.distribution = distribution.to_vec();
        coop_mut.accepted_player_idxs.clear();
        if invited_player_idxs.is_empty() {
            execute_agreement(state)?;
            undo_stack.set_checkpoint();
        } else {
            coop_mut.phase = VolkareCoopPhase::AwaitingResponses;
        }
        return Ok(());
    }

    // Assault proposal initiation.
    if state.pending_cooperative_assault.is_some()
        || state.cooperative_assault.is_some()
        || state.pending_volkare_attack.is_some()
    {
        return Err(ApplyError::InternalError(
            "VolkareCoop: another cooperative or Volkare encounter is active".into(),
        ));
    }
    if state.end_of_round_announced_by.is_some() {
        return Err(ApplyError::InternalError(
            "VolkareCoop: end of round announced".into(),
        ));
    }
    if state.scenario_end_triggered {
        return Err(ApplyError::InternalError(
            "VolkareCoop: scenario end triggered".into(),
        ));
    }
    let proposer = state
        .players
        .get(player_idx)
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: invalid proposer".into()))?;
    let proposer_pos = proposer
        .position
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: proposer has no position".into()))?;
    if proposer
        .flags
        .intersects(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "VolkareCoop: proposer has already acted or token is flipped".into(),
        ));
    }
    if !crate::pvp::other_players_on_hex(state, player_idx, proposer_pos).is_empty() {
        return Err(ApplyError::InternalError(
            "VolkareCoop: cannot propose from a space occupied by another player".into(),
        ));
    }
    let volkare_coord = state
        .volkare
        .as_ref()
        .and_then(|v| v.position)
        .filter(|&coord| crate::volkare::is_volkare_at(state, coord))
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: no active Volkare on map".into()))?;
    if !is_adjacent(proposer_pos, volkare_coord) {
        return Err(ApplyError::InternalError(
            "VolkareCoop: proposer not adjacent to Volkare".into(),
        ));
    }
    if invited_player_idxs.is_empty() {
        return Err(ApplyError::InternalError(
            "VolkareCoop: Assault requires at least one invitee".into(),
        ));
    }
    let mut seen_invitees = BTreeSet::new();
    for &inv_idx in invited_player_idxs {
        if inv_idx == player_idx || !seen_invitees.insert(inv_idx) {
            return Err(ApplyError::InternalError(
                "VolkareCoop: duplicate or self invitee".into(),
            ));
        }
        validate_invitee(state, inv_idx, volkare_coord)?;
    }

    let mut all_participants = vec![player_idx];
    all_participants.extend_from_slice(invited_player_idxs);
    validate_distribution(
        &all_participants,
        distribution,
        elite_total,
        common_total,
        false,
    )?;

    state.pending_volkare_coop = Some(PendingVolkareCoopState {
        mode: VolkareCoopMode::Assault,
        phase: VolkareCoopPhase::AwaitingResponses,
        volkare_coord,
        proposer_idx: player_idx,
        eligible_defender_idxs: Vec::new(),
        invited_player_idxs: invited_player_idxs.to_vec(),
        distribution: distribution.to_vec(),
        accepted_player_idxs: Vec::new(),
        shared_die_color: None,
        participants: Vec::new(),
        active_participant_idx: 0,
        claimed_provoked_hexes: Vec::new(),
    });
    Ok(())
}

fn validate_distribution(
    expected_participants: &[usize],
    distribution: &[VolkareCoopDistributionEntry],
    elite_total: u32,
    common_total: u32,
    allow_zero_participants: bool,
) -> Result<(), ApplyError> {
    if distribution.len() != expected_participants.len() {
        return Err(ApplyError::InternalError(
            "VolkareCoop: distribution length mismatch".into(),
        ));
    }
    let expected: BTreeSet<usize> = expected_participants.iter().copied().collect();
    let mut seen = BTreeSet::new();
    let mut elite_sum = 0u32;
    let mut common_sum = 0u32;
    let mut nonzero_count = 0usize;

    for entry in distribution {
        if !expected.contains(&entry.player_idx) || !seen.insert(entry.player_idx) {
            return Err(ApplyError::InternalError(
                "VolkareCoop: distribution contains unknown or duplicate participant".into(),
            ));
        }
        let share = entry.elite_count.saturating_add(entry.common_count);
        if share == 0 {
            if !allow_zero_participants {
                return Err(ApplyError::InternalError(
                    "VolkareCoop: each Assault participant must receive >= 1 token".into(),
                ));
            }
        } else {
            nonzero_count += 1;
        }
        elite_sum = elite_sum.saturating_add(entry.elite_count);
        common_sum = common_sum.saturating_add(entry.common_count);
    }
    if nonzero_count == 0 {
        return Err(ApplyError::InternalError(
            "VolkareCoop: at least one participant must receive >= 1 token".into(),
        ));
    }
    if elite_sum != elite_total || common_sum != common_total {
        return Err(ApplyError::InternalError(format!(
            "VolkareCoop: distribution ({elite_sum}E, {common_sum}C) != army ({elite_total}E, {common_total}C)"
        )));
    }
    Ok(())
}

/// Apply an invitee's accept/decline response to a pending Volkare cooperative proposal.
pub fn apply_respond_volkare_coop(
    state: &mut GameState,
    player_idx: usize,
    accept: bool,
) -> Result<bool, ApplyError> {
    let (mode, phase) = state
        .pending_volkare_coop
        .as_ref()
        .map(|c| (c.mode, c.phase))
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: no pending proposal".into()))?;
    if phase != VolkareCoopPhase::AwaitingResponses {
        return Err(ApplyError::InternalError(
            "VolkareCoop: proposal is not awaiting responses".into(),
        ));
    }
    let coop = state
        .pending_volkare_coop
        .as_ref()
        .expect("verified pending_volkare_coop");
    if !is_pending_responder(coop, player_idx) {
        return Err(ApplyError::InternalError(
            "VolkareCoop: player is not a pending responder".into(),
        ));
    }

    if !accept {
        match mode {
            VolkareCoopMode::Assault => {
                state.pending_volkare_coop = None;
            }
            VolkareCoopMode::Defense => {
                let coop = state
                    .pending_volkare_coop
                    .as_mut()
                    .expect("verified pending_volkare_coop");
                coop.phase = VolkareCoopPhase::Proposing;
                coop.invited_player_idxs.clear();
                coop.distribution.clear();
                coop.accepted_player_idxs.clear();
            }
        }
        return Ok(false);
    }

    let all_accepted = {
        let coop = state
            .pending_volkare_coop
            .as_mut()
            .expect("verified pending_volkare_coop");
        coop.accepted_player_idxs.push(player_idx);
        coop.invited_player_idxs
            .iter()
            .all(|idx| coop.accepted_player_idxs.contains(idx))
    };

    if all_accepted {
        execute_agreement(state)?;
        return Ok(true);
    }
    Ok(false)
}

/// Cancel a pending Volkare Cooperative Assault proposal (proposer only).
pub fn apply_cancel_volkare_coop(state: &mut GameState, player_idx: usize) -> Result<(), ApplyError> {
    let coop = state
        .pending_volkare_coop
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: no pending proposal".into()))?;
    if coop.mode != VolkareCoopMode::Assault || coop.phase != VolkareCoopPhase::AwaitingResponses {
        return Err(ApplyError::InternalError(
            "VolkareCoop: only pending Assault proposals can be cancelled".into(),
        ));
    }
    if coop.proposer_idx != player_idx {
        return Err(ApplyError::InternalError(
            "VolkareCoop: only proposer can cancel".into(),
        ));
    }
    state.pending_volkare_coop = None;
    Ok(())
}

/// Coordinator declines Cooperative Defense during `Proposing`, reporting failure to
/// `on_volkare_coop_finished` and advancing past Volkare's turn slot.
pub fn apply_decline_volkare_coop_defense(
    state: &mut GameState,
    player_idx: usize,
) -> Result<EndTurnResult, ApplyError> {
    let coop = state
        .pending_volkare_coop
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: no pending proposal".into()))?;
    if coop.mode != VolkareCoopMode::Defense || coop.phase != VolkareCoopPhase::Proposing {
        return Err(ApplyError::InternalError(
            "VolkareCoop: cannot decline outside Defense proposing phase".into(),
        ));
    }
    if coop.proposer_idx != player_idx {
        return Err(ApplyError::InternalError(
            "VolkareCoop: only Defense coordinator can decline".into(),
        ));
    }
    let eligible_defender_idxs = coop.eligible_defender_idxs.clone();
    state.pending_volkare_coop = None;
    let volkare_army_defeated = state
        .volkare
        .as_ref()
        .and_then(|v| v.army.as_ref())
        .is_some_and(VolkareArmyState::is_defeated);
    let participants = eligible_defender_idxs
        .into_iter()
        .map(|player_idx| VolkareCoopParticipantOutcome {
            player_idx,
            took_full_turn: false,
            combat_outcome: None,
        })
        .collect();
    let outcome = VolkareCoopOutcome {
        mode: VolkareCoopMode::Defense,
        agreement_reached: false,
        all_succeeded: false,
        volkare_army_defeated,
        troops_defeated: Vec::new(),
        participants,
    };
    Ok(crate::end_turn::finish_volkare_coop_turn_and_advance(
        state, outcome,
    ))
}

/// Execute agreement once all required participants accept (or Defense coordinator fights alone).
fn execute_agreement(state: &mut GameState) -> Result<(), ApplyError> {
    let (mode, proposer_idx, invited_player_idxs, distribution) = {
        let coop = state
            .pending_volkare_coop
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("VolkareCoop: missing state".into()))?;
        (
            coop.mode,
            coop.proposer_idx,
            coop.invited_player_idxs.clone(),
            coop.distribution.clone(),
        )
    };

    // 1. Assault flips invitees' Round Order tokens (not proposer) and marks proposer as acted.
    if mode == VolkareCoopMode::Assault {
        for &inv_idx in &invited_player_idxs {
            state.players[inv_idx]
                .flags
                .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
        }
        state.players[proposer_idx]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    }

    // 2. Roll Volkare's mana die once for all legs.
    let shared_die = crate::volkare::roll_volkare_mana_die(state)
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: Volkare missing".into()))?;

    // 3. Split army into Elite/Common, shuffle each pool independently, and reveal all tokens.
    let (mut elite_pool, mut common_pool) = {
        let army = state
            .volkare
            .as_mut()
            .and_then(|v| v.army.as_mut())
            .ok_or_else(|| ApplyError::InternalError("VolkareCoop: army missing".into()))?;
        let pools = split_volkare_army_by_group(&army.tokens);
        crate::volkare_army::reveal_all_volkare_tokens(army);
        pools
    };
    state.rng.shuffle(&mut elite_pool);
    state.rng.shuffle(&mut common_pool);

    // 4. Order participating players (excluding 0-token Defense opt-outs) in cyclic Round Order.
    let dist_by_idx: BTreeMap<usize, VolkareCoopDistributionEntry> = distribution
        .into_iter()
        .filter(|e| e.elite_count + e.common_count >= 1)
        .map(|e| (e.player_idx, e))
        .collect();
    let start_turn_idx = match mode {
        VolkareCoopMode::Assault => {
            let proposer_id = &state.players[proposer_idx].id;
            state
                .turn_order
                .iter()
                .position(|id| id == proposer_id)
                .unwrap_or(state.current_player_index as usize)
        }
        VolkareCoopMode::Defense => {
            (state.current_player_index as usize + 1) % state.turn_order.len().max(1)
        }
    };
    let ordered_idxs: Vec<usize> = round_order_participants(state, start_turn_idx, |id| {
        state
            .players
            .iter()
            .position(|p| p.id == *id)
            .is_some_and(|idx| dist_by_idx.contains_key(&idx))
    })
    .collect();

    let mut elite_cursor = 0usize;
    let mut common_cursor = 0usize;
    let mut participants = Vec::with_capacity(ordered_idxs.len());
    for p_idx in ordered_idxs {
        let entry = dist_by_idx[&p_idx];
        let elite_end = (elite_cursor + entry.elite_count as usize).min(elite_pool.len());
        let common_end = (common_cursor + entry.common_count as usize).min(common_pool.len());
        let mut assigned_troop_ids = Vec::with_capacity(
            (elite_end - elite_cursor) + (common_end - common_cursor),
        );
        assigned_troop_ids.extend_from_slice(&elite_pool[elite_cursor..elite_end]);
        assigned_troop_ids.extend_from_slice(&common_pool[common_cursor..common_end]);
        elite_cursor = elite_end;
        common_cursor = common_end;

        let player = &state.players[p_idx];
        participants.push(VolkareCoopParticipant {
            player_id: player.id.clone(),
            player_idx: p_idx,
            assault_origin: (mode == VolkareCoopMode::Assault)
                .then_some(player.position)
                .flatten(),
            elite_count: entry.elite_count,
            common_count: entry.common_count,
            assigned_troop_ids,
            took_full_turn: None,
            entered: false,
            completed: false,
            succeeded: false,
            combat_outcome: None,
        });
    }

    let first_idx = participants
        .first()
        .map(|p| p.player_idx)
        .ok_or_else(|| ApplyError::InternalError("VolkareCoop: no participants".into()))?;
    let next_phase = match mode {
        VolkareCoopMode::Assault => VolkareCoopPhase::PreMove,
        VolkareCoopMode::Defense => VolkareCoopPhase::AwaitingAttention,
    };

    let coop = state
        .pending_volkare_coop
        .as_mut()
        .expect("verified pending_volkare_coop");
    coop.shared_die_color = Some(shared_die);
    coop.participants = participants;
    coop.active_participant_idx = 0;
    coop.phase = next_phase;

    begin_participant_window(state, mode, first_idx);
    Ok(())
}

fn begin_participant_window(state: &mut GameState, mode: VolkareCoopMode, player_idx: usize) {
    let player = &mut state.players[player_idx];
    player.pending.stash_turn_start_pending();
    if mode == VolkareCoopMode::Defense {
        let choice = PendingVolkareAttackChoice {
            can_flee: false,
            token_already_flipped: player
                .flags
                .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
        };
        player.pending.active = Some(ActivePending::VolkareAttack(choice));
    }
}

/// Apply Attention-to-Combat choice (`FaceVolkareFullTurn` | `FaceVolkareLimited`)
/// for the active defender inside `VolkareCoopPhase::AwaitingAttention`.
pub(crate) fn apply_attention_decision(
    state: &mut GameState,
    player_idx: usize,
    decision: VolkareAttackDecision,
) -> Result<(), ApplyError> {
    if decision == VolkareAttackDecision::Flee {
        return Err(ApplyError::InternalError(
            "VolkareCoop: cannot flee cooperative defense".into(),
        ));
    }
    let (troop_token_ids, shared_die_color, volkare_coord) = {
        let coop = state
            .pending_volkare_coop
            .as_ref()
            .filter(|c| {
                c.mode == VolkareCoopMode::Defense
                    && c.phase == VolkareCoopPhase::AwaitingAttention
            })
            .ok_or_else(|| {
                ApplyError::InternalError("VolkareCoop: not awaiting attention".into())
            })?;
        let participant = coop
            .participants
            .get(coop.active_participant_idx)
            .filter(|p| p.player_idx == player_idx)
            .ok_or_else(|| {
                ApplyError::InternalError("VolkareCoop: not the active defender".into())
            })?;
        (
            participant.assigned_troop_ids.clone(),
            coop.shared_die_color,
            coop.volkare_coord,
        )
    };

    let full = decision == VolkareAttackDecision::FaceVolkareFullTurn;
    if full {
        if state.players[player_idx]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
        {
            return Err(ApplyError::InternalError(
                "VolkareCoop: Round Order token already flipped".into(),
            ));
        }
        if !has_non_wound_cards(state, player_idx) {
            return Err(ApplyError::InternalError(
                "VolkareCoop: cannot take Full Turn with only Wounds in hand".into(),
            ));
        }
    }

    let options = crate::combat::VolkareCombatOptions {
        troop_token_ids,
        pre_rolled_die: shared_die_color,
        is_at_fortified_site: false,
        is_wall_fortified: false,
        assault_origin: None,
        combat_hex_coord: Some(volkare_coord),
        night_mana_rules: false,
        units_allowed: true,
        provoked_entries: Vec::new(),
    };
    crate::combat::execute_enter_volkare_combat(state, player_idx, options)
        .map_err(|err| ApplyError::InternalError(format!("VolkareCoop combat: {err:?}")))?;

    let player = &mut state.players[player_idx];
    player.pending.active = None;
    let coop = state
        .pending_volkare_coop
        .as_mut()
        .expect("verified pending_volkare_coop");
    coop.phase = VolkareCoopPhase::InCombat;
    coop.participants[coop.active_participant_idx].took_full_turn = Some(full);

    if full {
        player.flags.insert(
            PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE,
        );
        crate::end_turn::start_player_turn(state, player_idx);
    } else {
        player
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
    }
    Ok(())
}

/// Move the active Volkare Cooperative Assault participant from their `assault_origin`
/// onto Volkare's hex and enter their sequential combat leg.
pub(crate) fn apply_pre_move_entry(
    state: &mut GameState,
    player_idx: usize,
    target: HexCoord,
    undo_stack: &mut UndoStack,
) -> Result<(), ApplyError> {
    if !is_in_pre_move(state, player_idx) {
        return Err(ApplyError::InternalError(
            "VolkareCoop: not in cooperative Pre-Move window".into(),
        ));
    }
    let (
        volkare_coord,
        assault_origin,
        troop_token_ids,
        shared_die_color,
        claimed_provoked_hexes,
        entry_cost,
    ) = {
        let coop = state
            .pending_volkare_coop
            .as_ref()
            .expect("verified pending_volkare_coop");
        if target != coop.volkare_coord {
            return Err(ApplyError::InternalError(
                "VolkareCoop: must move directly onto Volkare's hex".into(),
            ));
        }
        let participant = coop
            .participants
            .get(coop.active_participant_idx)
            .ok_or_else(|| ApplyError::InternalError("VolkareCoop: missing participant".into()))?;
        let origin = participant
            .assault_origin
            .ok_or_else(|| ApplyError::InternalError("VolkareCoop: missing origin".into()))?;
        (
            coop.volkare_coord,
            origin,
            participant.assigned_troop_ids.clone(),
            coop.shared_die_color,
            coop.claimed_provoked_hexes.clone(),
            entry_move_cost(state, player_idx, coop),
        )
    };
    if state.players[player_idx].move_points < entry_cost {
        return Err(ApplyError::InternalError(format!(
            "VolkareCoop: need at least {entry_cost} Move to enter Volkare's hex"
        )));
    }

    // Earlier participant in Round Order fights any shared provoked rampaging hex.
    let provoked_hexes: Vec<HexCoord> =
        crate::movement::find_provoked_rampaging_enemies(state, player_idx, assault_origin, target)
            .into_iter()
            .filter(|h| {
                !claimed_provoked_hexes.contains(h)
                    && crate::movement::hex_has_active_rampaging(state, *h)
            })
            .collect();
    let mut provoked_entries: Vec<crate::combat::CombatEnemyEntry> = provoked_hexes
        .iter()
        .flat_map(|&h| crate::movement::collect_rampaging_entries_at_hex(state, h))
        .collect();
    let pursuit_movers = crate::pursuit::snapshot_pursuit_turn(state, player_idx, true)
        .map_err(|e| ApplyError::InternalError(format!("VolkareCoop pursuit: {e:?}")))?
        .map(|snap| {
            crate::movement::extend_entries_dedup_pursuers(
                &mut provoked_entries,
                snap.attacking_entries,
            );
            let mover_ids = crate::movement::filter_unengaged_pursuer_movers(
                snap.mover_ids,
                &provoked_entries,
            );
            (mover_ids, snap.unflipped_count)
        });

    let is_at_fortified_site = crate::movement::is_volkare_hex_fortified(state, target);
    let is_wall_fortified = crate::movement::has_wall_between(&state.map, assault_origin, target);

    crate::combat::execute_enter_volkare_combat(
        state,
        player_idx,
        crate::combat::VolkareCombatOptions {
            troop_token_ids,
            provoked_entries,
            pre_rolled_die: shared_die_color,
            is_at_fortified_site,
            is_wall_fortified,
            assault_origin: Some(assault_origin),
            combat_hex_coord: Some(volkare_coord),
            night_mana_rules: false,
            units_allowed: true,
        },
    )
    .map_err(|err| ApplyError::InternalError(format!("VolkareCoop combat: {err:?}")))?;

    undo_stack.set_checkpoint();

    let player = &mut state.players[player_idx];
    player.last_move_from = Some(assault_origin);
    player.position = Some(target);
    crate::movement::record_move_step(player, assault_origin, target);
    player.move_points = 0;
    player.flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);
    player.units_recruited_this_interaction.clear();

    if let Some(coop) = state.pending_volkare_coop.as_mut() {
        coop.phase = VolkareCoopPhase::InCombat;
        if let Some(participant) = coop.participants.get_mut(coop.active_participant_idx) {
            participant.entered = true;
        }
        for hex in provoked_hexes {
            if !coop.claimed_provoked_hexes.contains(&hex) {
                coop.claimed_provoked_hexes.push(hex);
            }
        }
    }

    if let Some((mover_ids, unflipped_count)) = pursuit_movers {
        crate::pursuit::advance_pursuit_movers(
            state,
            player_idx,
            mover_ids,
            false,
            None,
            true,
            unflipped_count,
        );
    }

    Ok(())
}

/// Skip Volkare entry when the active Assault participant cannot afford entry and has
/// zero other non-`Undo` actions available (deadlock safeguard).
pub(crate) fn skip_unaffordable_entry(
    state: &mut GameState,
    player_idx: usize,
) -> Result<(), ApplyError> {
    if !is_in_pre_move(state, player_idx) {
        return Err(ApplyError::InternalError(
            "VolkareCoop: not in cooperative Pre-Move window".into(),
        ));
    }
    let can_afford = state.pending_volkare_coop.as_ref().is_some_and(|coop| {
        state.players[player_idx].move_points >= entry_move_cost(state, player_idx, coop)
    });
    if can_afford {
        return Err(ApplyError::InternalError(
            "VolkareCoop: participant can still afford entry".into(),
        ));
    }
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let next = {
        let coop = state
            .pending_volkare_coop
            .as_mut()
            .expect("verified pending_volkare_coop");
        let idx = coop.active_participant_idx;
        if let Some(participant) = coop.participants.get_mut(idx) {
            participant.completed = true;
            participant.succeeded = false;
        }
        if idx + 1 < coop.participants.len() {
            coop.active_participant_idx = idx + 1;
            Some((coop.mode, coop.participants[idx + 1].player_idx))
        } else {
            None
        }
    };
    if let Some((mode, next_idx)) = next {
        if mode == VolkareCoopMode::Assault {
            crate::cooperative_assault::begin_invitee_pre_move(state, next_idx);
        } else {
            begin_participant_window(state, mode, next_idx);
        }
    } else {
        let _ = finalize_volkare_coop(state, player_idx);
    }
    Ok(())
}

/// Handle completion of the active participant's Volkare combat leg.
///
/// Advances to the next participant if any remain; otherwise finalizes the cooperative
/// assault or defense (Source dice are kept intact until Step 8 / post-defense cleanup).
pub(crate) fn on_leg_combat_ended(
    state: &mut GameState,
    player_idx: usize,
    combat_outcome: Option<VolkareCombatOutcome>,
) -> Option<EndTurnResult> {
    let next = {
        let coop = state.pending_volkare_coop.as_mut()?;
        let idx = coop.active_participant_idx;
        if let Some(participant) = coop.participants.get_mut(idx) {
            participant.completed = true;
            participant.succeeded = combat_outcome
                .as_ref()
                .is_some_and(|o| o.all_troops_in_combat_defeated);
            participant.combat_outcome = combat_outcome;
        }
        if idx + 1 < coop.participants.len() {
            coop.active_participant_idx = idx + 1;
            let mode = coop.mode;
            coop.phase = match mode {
                VolkareCoopMode::Assault => VolkareCoopPhase::PreMove,
                VolkareCoopMode::Defense => VolkareCoopPhase::AwaitingAttention,
            };
            Some((mode, coop.participants[idx + 1].player_idx))
        } else {
            None
        }
    };

    if let Some((mode, next_idx)) = next {
        if mode == VolkareCoopMode::Assault {
            crate::cooperative_assault::begin_invitee_pre_move(state, next_idx);
        } else {
            begin_participant_window(state, mode, next_idx);
        }
        return None;
    }

    finalize_volkare_coop(state, player_idx)
}

fn finalize_volkare_coop(
    state: &mut GameState,
    acting_player_idx: usize,
) -> Option<EndTurnResult> {
    let coop = state.pending_volkare_coop.take()?;
    let volkare_army_defeated = state
        .volkare
        .as_ref()
        .and_then(|v| v.army.as_ref())
        .is_some_and(VolkareArmyState::is_defeated);
    let all_succeeded =
        volkare_army_defeated && coop.participants.iter().all(|p| p.succeeded);

    let mut troops_defeated = Vec::new();
    let mut full_turn_defender_idxs = Vec::new();
    let mut participant_outcomes = Vec::with_capacity(coop.participants.len());
    for participant in &coop.participants {
        if let Some(ref co) = participant.combat_outcome {
            troops_defeated.extend(co.troops_defeated.iter().cloned());
        }
        if participant.took_full_turn == Some(true) {
            full_turn_defender_idxs.push(participant.player_idx);
        }
        participant_outcomes.push(VolkareCoopParticipantOutcome {
            player_idx: participant.player_idx,
            took_full_turn: participant.took_full_turn.unwrap_or(false),
            combat_outcome: participant.combat_outcome.clone(),
        });
    }

    if volkare_army_defeated {
        crate::volkare::remove_volkare_from_map(state);
        if state
            .volkare_camp
            .as_ref()
            .is_some_and(|c| !c.is_conquered && c.coord == coop.volkare_coord)
        {
            crate::action_pipeline::combat_end::finalize_volkare_camp_conquest(
                state,
                coop.volkare_coord,
            );
        }
    }
    crate::volkare::record_volkare_combat_result(
        state,
        troops_defeated.len(),
        volkare_army_defeated,
        coop.mode == VolkareCoopMode::Defense,
        &full_turn_defender_idxs,
    );

    let outcome = VolkareCoopOutcome {
        mode: coop.mode,
        agreement_reached: true,
        all_succeeded,
        volkare_army_defeated,
        troops_defeated,
        participants: participant_outcomes,
    };

    match coop.mode {
        VolkareCoopMode::Assault => {
            let staying = all_succeeded.then_some(coop.proposer_idx);
            for participant in &coop.participants {
                if !participant.entered || staying == Some(participant.player_idx) {
                    continue;
                }
                let Some(origin) = participant.assault_origin else {
                    continue;
                };
                if let Some(player) = state.players.get_mut(participant.player_idx) {
                    let from = player.position;
                    player.position = Some(origin);
                    if player.turn_move_history.len() >= 2
                        && player.turn_move_history[player.turn_move_history.len() - 2] == origin
                    {
                        player.turn_move_history.pop();
                    }
                    if participant.player_idx != acting_player_idx {
                        if let Some(from) = from.filter(|&pos| pos != origin) {
                            state.event_buffer.push(GameEvent::PlayerMoved {
                                player_id: participant.player_id.clone(),
                                from,
                                to: origin,
                            });
                        }
                    }
                }
            }
            let participant_ids: Vec<PlayerId> = coop
                .participants
                .iter()
                .map(|p| p.player_id.clone())
                .collect();
            state.last_volkare_coop_outcome = Some(outcome);
            crate::cooperative_assault::begin_post_assault_end_turn(
                state,
                coop.proposer_idx,
                &participant_ids,
            );
            None
        }
        VolkareCoopMode::Defense => {
            let mut full_turn_ids = Vec::new();
            for participant in &coop.participants {
                if participant.took_full_turn == Some(true) {
                    full_turn_ids.push(participant.player_id.clone());
                } else {
                    crate::end_turn::cleanup_limited_combat_turn(state, participant.player_idx);
                    state.players[participant.player_idx]
                        .pending
                        .restore_stashed_turn_start_pending();
                }
            }
            if full_turn_ids.is_empty() {
                Some(crate::end_turn::finish_volkare_coop_turn_and_advance(
                    state, outcome,
                ))
            } else {
                crate::cooperative_assault::begin_volkare_defense_end_turn(
                    state,
                    &full_turn_ids,
                    outcome,
                );
                None
            }
        }
    }
}

/// Scenario seam invoked when a Volkare Cooperative Defense completes (`#506`, `#508`).
pub(crate) fn on_volkare_coop_finished(
    state: &mut GameState,
    outcome: VolkareCoopOutcome,
) -> VolkareTurnOutcome {
    crate::volkare::handle_volkare_coop_finished(state, outcome)
}

/// Enumerate eligible invitees for a Cooperative Assault on Volkare at `volkare_coord`.
pub(crate) fn find_eligible_assault_invitees(
    state: &GameState,
    initiator_idx: usize,
    volkare_coord: HexCoord,
) -> Vec<usize> {
    crate::cooperative_assault::find_eligible_invitees(state, initiator_idx, volkare_coord)
}
