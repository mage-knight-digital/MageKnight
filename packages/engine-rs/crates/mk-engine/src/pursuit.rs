//! Shades of Tezla `Pursuit` enemy ability — tracking, BFS movement, and resolution.
//!
//! Consumed by combat/movement/turn flow and downstream variant `#518`.

use std::collections::{BTreeMap, VecDeque};

use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::sites::{get_site_properties, is_fortified};
use mk_types::enums::{CombatContext, EnemyAbilityType, RampagingEnemyType, Terrain};
use mk_types::hex::HexCoord;
use mk_types::ids::{EnemyId, EnemyTokenId, PlayerId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, PendingPursuitMoveChoice};
use mk_types::state::{GameState, PlayerFlags, PursuingEnemy};

use crate::combat::{self, CombatEnemyEntry, CombatError, EnterCombatOptions};

/// Snapshot of a player's pursuing enemies at the moment movement ends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PursuitSnapshot {
    /// Adjacent face-up pursuers joining combat (sorted deterministically by `pursuer_id`).
    pub attacking_entries: Vec<CombatEnemyEntry>,
    /// Face-up pursuers that do not attack this turn and must attempt to move one hex.
    pub mover_ids: Vec<u64>,
    /// Number of flipped (stunned) pursuers that flipped back face-up instead of moving/attacking.
    pub unflipped_count: u32,
}

/// Outcome of running end-of-movement Pursuit resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PursuitResolutionOutcome {
    /// Already resolved this turn or player has no active pursuers.
    NotApplicable,
    /// All pursuers were handled without pausing for a tie-break choice.
    Completed {
        entered_combat: bool,
        unflipped_count: u32,
        moved_count: u32,
    },
    /// Paused on `ActivePending::PursuitMoveChoice` waiting for a tie-break hex click.
    AwaitingMoveChoice { entered_combat: bool },
}

/// Assign an enemy token to pursue `target_player_id` starting at `coord`.
///
/// Allocates a unique `pursuer_id` from `GameState::next_instance_counter` and returns it.
pub fn assign_pursuer(
    state: &mut GameState,
    token_id: EnemyTokenId,
    coord: HexCoord,
    target_player_id: PlayerId,
) -> Result<u64, CombatError> {
    assign_pursuer_with_rampaging(state, token_id, coord, target_player_id, None)
}

/// Assign a rampaging enemy token (spawned via the Pursuit Variant) to pursue `target_player_id`.
///
/// Preserves its [`RampagingEnemyType`] so it remains rampaging for all players and grants
/// the matching reputation bonus when defeated.
pub fn assign_rampaging_pursuer(
    state: &mut GameState,
    token_id: EnemyTokenId,
    coord: HexCoord,
    target_player_id: PlayerId,
    rampaging_type: RampagingEnemyType,
) -> Result<u64, CombatError> {
    assign_pursuer_with_rampaging(
        state,
        token_id,
        coord,
        target_player_id,
        Some(rampaging_type),
    )
}

fn assign_pursuer_with_rampaging(
    state: &mut GameState,
    token_id: EnemyTokenId,
    coord: HexCoord,
    target_player_id: PlayerId,
    rampaging_type: Option<RampagingEnemyType>,
) -> Result<u64, CombatError> {
    let enemy_id_str = enemy_id_from_token(&token_id);
    let color = get_enemy(&enemy_id_str)
        .ok_or_else(|| CombatError::UnknownEnemy(enemy_id_str.clone()))?
        .color;
    let id = state.next_instance_counter;
    state.next_instance_counter += 1;
    let from_setup_tile = state.map.hexes.get(&coord.key()).is_some_and(|hex| {
        mk_data::tiles::is_starting_tile(hex.tile_id)
            || state.map.setup_tile_ids.contains(&hex.tile_id)
    });
    state.pursuing_enemies.push(PursuingEnemy {
        id,
        token_id,
        enemy_id: EnemyId::from(enemy_id_str),
        color,
        target_player_id,
        coord,
        is_flipped: false,
        rampaging_type,
        from_setup_tile,
    });
    Ok(id)
}

/// Whether the static enemy definition for `enemy_id` has `EnemyAbilityType::Pursuit`.
pub fn has_pursuit_ability(enemy_id: &str) -> bool {
    get_enemy(enemy_id).is_some_and(|def| def.abilities.contains(&EnemyAbilityType::Pursuit))
}

/// Whether any active pursuing enemy is currently targeting `state.players[player_idx]`.
pub fn has_pursuers_for_player(state: &GameState, player_idx: usize) -> bool {
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    state
        .pursuing_enemies
        .iter()
        .any(|p| p.target_player_id == player.id)
}

/// Whether pursuing enemies may legally attack `state.players[player_idx]` at their current hex.
///
/// Rulebook: safe locations are fortified sites not being assaulted this turn and inhabited sites
/// that are not burned. Burned monasteries, magical glades, adventure sites, and open terrain are
/// attackable.
pub fn is_pursuit_attackable_location(
    state: &GameState,
    player_idx: usize,
    is_assaulting_site: bool,
) -> bool {
    let Some(hero_pos) = state.players.get(player_idx).and_then(|p| p.position) else {
        return false;
    };
    let Some(hex) = state.map.hexes.get(&hero_pos.key()) else {
        return true;
    };
    if let Some(ref site) = hex.site {
        let props = get_site_properties(site.site_type);
        if props.fortified {
            return is_assaulting_site;
        }
        if props.inhabited && !site.is_burned {
            return false;
        }
    }
    true
}

/// Whether a revealed hex may be entered or traversed by a pursuing enemy.
///
/// Mountains and lakes are passable; unrevealed hexes, Ocean, fortified sites, and hexes
/// occupied by another player's Hero are impassable.
fn is_pursuer_passable(
    state: &GameState,
    coord: HexCoord,
    target_player_id: &PlayerId,
) -> bool {
    let Some(hex) = state.map.hexes.get(&coord.key()) else {
        return false;
    };
    if hex.terrain == Terrain::Ocean {
        return false;
    }
    if hex
        .site
        .as_ref()
        .is_some_and(|s| is_fortified(s.site_type))
    {
        return false;
    }
    let has_other_hero = state
        .players
        .iter()
        .any(|p| p.id != *target_player_id && p.position == Some(coord));
    !has_other_hero
}

/// Compute all tied closest adjacent revealed hexes a pursuer at `from` can step into.
///
/// Closeness is measured by BFS shortest-path length over revealed non-Ocean hexes that are
/// passable to pursuing enemies (mountains and lakes are traversable; fortified sites and hexes
/// occupied by another player's Hero are excluded during both BFS expansion and candidate
/// selection, while `hero_pos` itself stays valid as the `dist = 0` seed). Results are sorted
/// by `(q, r)`.
pub fn compute_pursuit_best_moves(
    state: &GameState,
    from: HexCoord,
    hero_pos: HexCoord,
    target_player_id: &PlayerId,
) -> Vec<HexCoord> {
    let mut dist: BTreeMap<(i32, i32), u32> = BTreeMap::new();
    let mut queue: VecDeque<HexCoord> = VecDeque::new();

    if state
        .map
        .hexes
        .get(&hero_pos.key())
        .is_some_and(|h| h.terrain != Terrain::Ocean)
    {
        dist.insert((hero_pos.q, hero_pos.r), 0);
        queue.push_back(hero_pos);
    }

    while let Some(cur) = queue.pop_front() {
        let cur_dist = dist[&(cur.q, cur.r)];
        for next in cur.neighbors() {
            let key = (next.q, next.r);
            if dist.contains_key(&key) {
                continue;
            }
            if !is_pursuer_passable(state, next, target_player_id) {
                continue;
            }
            dist.insert(key, cur_dist + 1);
            queue.push_back(next);
        }
    }

    let current_dist = dist.get(&(from.q, from.r)).copied().unwrap_or(u32::MAX);

    let mut neighbors = from.neighbors();
    neighbors.sort_by_key(|c| (c.q, c.r));

    let mut best_dist = current_dist;
    let mut best_hexes = Vec::new();

    for cand in neighbors {
        if !is_pursuer_passable(state, cand, target_player_id) {
            continue;
        }
        let Some(&cand_dist) = dist.get(&(cand.q, cand.r)) else {
            continue;
        };
        if cand_dist >= current_dist {
            continue;
        }
        if cand_dist < best_dist {
            best_dist = cand_dist;
            best_hexes.clear();
            best_hexes.push(cand);
        } else if cand_dist == best_dist {
            best_hexes.push(cand);
        }
    }

    best_hexes
}

/// Read-only preparation result for [`snapshot_pursuit_turn`], allowing callers
/// like cooperative city entry to validate everything else before committing
/// `PURSUIT_RESOLVED_THIS_TURN`, `move_points = 0`, and pursuer unflips.
#[derive(Debug, Clone)]
pub(crate) struct PreparedPursuitSnapshot {
    pub(crate) snapshot: PursuitSnapshot,
    to_unflip: Vec<usize>,
}

/// Pure read-only counterpart to [`snapshot_pursuit_turn`].
pub(crate) fn prepare_pursuit_turn(
    state: &GameState,
    player_idx: usize,
    is_assaulting_site: bool,
) -> Result<Option<PreparedPursuitSnapshot>, CombatError> {
    let Some(player) = state.players.get(player_idx) else {
        return Ok(None);
    };
    if player
        .flags
        .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN)
    {
        return Ok(None);
    }
    if !has_pursuers_for_player(state, player_idx) {
        return Ok(None);
    }
    let Some(hero_pos) = player.position else {
        return Ok(None);
    };
    let target_player_id = player.id.clone();
    let can_attack = is_pursuit_attackable_location(state, player_idx, is_assaulting_site);

    let mut indices: Vec<usize> = state
        .pursuing_enemies
        .iter()
        .enumerate()
        .filter(|(_, p)| p.target_player_id == target_player_id)
        .map(|(i, _)| i)
        .collect();
    indices.sort_by_key(|&i| state.pursuing_enemies[i].id);

    let mut snapshot = PursuitSnapshot::default();
    let mut to_unflip = Vec::new();

    for idx in indices {
        let p = &state.pursuing_enemies[idx];
        let is_adj = p.coord.distance(hero_pos) <= 1;
        if p.is_flipped {
            let would_act = (can_attack && is_adj)
                || !compute_pursuit_best_moves(state, p.coord, hero_pos, &target_player_id)
                    .is_empty();
            if would_act {
                to_unflip.push(idx);
            }
        } else if can_attack && is_adj {
            let enemy_id_str = enemy_id_from_token(&p.token_id);
            if get_enemy(&enemy_id_str).is_none() {
                return Err(CombatError::UnknownEnemy(enemy_id_str));
            }
            snapshot.attacking_entries.push(CombatEnemyEntry::pursuer(
                p.id,
                p.token_id.clone(),
                p.color,
            ));
        } else {
            snapshot.mover_ids.push(p.id);
        }
    }

    Ok(Some(PreparedPursuitSnapshot {
        snapshot,
        to_unflip,
    }))
}

/// Commit a previously prepared Pursuit snapshot (sets `PURSUIT_RESOLVED_THIS_TURN`,
/// clears `move_points`, and unflips stunned pursuers that would act).
pub(crate) fn commit_pursuit_snapshot(
    state: &mut GameState,
    player_idx: usize,
    mut prepared: PreparedPursuitSnapshot,
) -> PursuitSnapshot {
    let player_mut = &mut state.players[player_idx];
    player_mut
        .flags
        .insert(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    player_mut.move_points = 0;

    for idx in prepared.to_unflip {
        state.pursuing_enemies[idx].is_flipped = false;
        prepared.snapshot.unflipped_count += 1;
    }

    prepared.snapshot
}

/// Snapshot and classify all pursuers targeting `player_idx`, setting
/// `PURSUIT_RESOLVED_THIS_TURN` and zeroing `move_points`.
///
/// Validates every attacking pursuer's enemy definition before mutating state so errors never
/// leave `PURSUIT_RESOLVED_THIS_TURN`, `move_points`, or `is_flipped` half-updated.
/// Flipped (stunned) pursuers that would move or attack flip back face-up immediately and skip
/// acting this turn. Returns `Ok(None)` if already resolved this turn or if the player has no
/// pursuers or position.
pub fn snapshot_pursuit_turn(
    state: &mut GameState,
    player_idx: usize,
    is_assaulting_site: bool,
) -> Result<Option<PursuitSnapshot>, CombatError> {
    let Some(prepared) = prepare_pursuit_turn(state, player_idx, is_assaulting_site)? else {
        return Ok(None);
    };
    Ok(Some(commit_pursuit_snapshot(state, player_idx, prepared)))
}

/// Process a list of non-attacking pursuers sequentially, pausing with
/// `ActivePending::PursuitMoveChoice` on the first tie-break choice.
pub fn advance_pursuit_movers(
    state: &mut GameState,
    player_idx: usize,
    mover_ids: Vec<u64>,
    resume_end_turn: bool,
    deferred_action: Option<Box<LegalAction>>,
    entered_combat: bool,
    unflipped_count: u32,
) -> PursuitResolutionOutcome {
    let Some(hero_pos) = state.players.get(player_idx).and_then(|p| p.position) else {
        return PursuitResolutionOutcome::Completed {
            entered_combat,
            unflipped_count,
            moved_count: 0,
        };
    };
    let target_player_id = state.players[player_idx].id.clone();

    let mut moved_count = 0u32;
    let mut iter = mover_ids.into_iter();
    while let Some(pursuer_id) = iter.next() {
        let Some(p_idx) = state.pursuing_enemies.iter().position(|p| p.id == pursuer_id) else {
            continue;
        };
        let from = state.pursuing_enemies[p_idx].coord;
        let candidates = compute_pursuit_best_moves(state, from, hero_pos, &target_player_id);
        match candidates.len() {
            0 => {}
            1 => {
                state.pursuing_enemies[p_idx].coord = candidates[0];
                moved_count += 1;
            }
            _ => {
                let enemy_id = state.pursuing_enemies[p_idx].enemy_id.clone();
                let remaining_pursuer_ids: Vec<u64> = iter.collect();
                state.players[player_idx].pending.stash_turn_start_pending();
                state.players[player_idx].pending.active =
                    Some(ActivePending::PursuitMoveChoice(PendingPursuitMoveChoice {
                        pursuer_id,
                        enemy_id,
                        from,
                        candidate_hexes: candidates,
                        remaining_pursuer_ids,
                        resume_end_turn,
                        deferred_action,
                    }));
                return PursuitResolutionOutcome::AwaitingMoveChoice { entered_combat };
            }
        }
    }

    PursuitResolutionOutcome::Completed {
        entered_combat,
        unflipped_count,
        moved_count,
    }
}

/// Full end-of-movement Pursuit resolution (standalone combat entry or mover advancement).
///
/// When `already_in_combat` is `true`, adjacent attackers are expected to have been attached to
/// the existing combat via [`snapshot_pursuit_turn`].
pub fn resolve_pursuit_end_of_movement(
    state: &mut GameState,
    player_idx: usize,
    is_assaulting_site: bool,
    already_in_combat: bool,
    resume_end_turn: bool,
    deferred_action: Option<Box<LegalAction>>,
) -> Result<PursuitResolutionOutcome, CombatError> {
    let Some(snapshot) = snapshot_pursuit_turn(state, player_idx, is_assaulting_site)? else {
        return Ok(PursuitResolutionOutcome::NotApplicable);
    };

    let mut entered_combat = false;
    let mut effective_deferred = deferred_action;
    let mut effective_resume_end_turn = resume_end_turn;

    if !snapshot.attacking_entries.is_empty() && !already_in_combat {
        combat::execute_enter_combat_entries(
            state,
            player_idx,
            &snapshot.attacking_entries,
            false,
            None,
            EnterCombatOptions {
                units_allowed: true,
                night_mana_rules: false,
                discard_enemies_on_failure: false,
                combat_context: CombatContext::Pursuit,
                ..Default::default()
            },
        )?;
        let player = &mut state.players[player_idx];
        player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        player.flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        entered_combat = true;
        // Forced Pursuit combat supersedes any attempted voluntary action or end-turn.
        effective_deferred = None;
        effective_resume_end_turn = false;
    }

    Ok(advance_pursuit_movers(
        state,
        player_idx,
        snapshot.mover_ids,
        effective_resume_end_turn,
        effective_deferred,
        entered_combat,
        snapshot.unflipped_count,
    ))
}

/// Resolution result after applying `LegalAction::ResolvePursuitMove`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PursuitMoveApplyOutcome {
    /// Another pursuer tie-break choice is now active.
    AwaitingNextChoice,
    /// All pursuers finished; resume `end_turn::end_turn()`.
    ResumeEndTurn,
    /// All pursuers finished; dispatch the saved voluntary action.
    DispatchDeferred(Box<LegalAction>),
    /// All pursuers finished with nothing deferred.
    Done,
}

/// Apply `LegalAction::ResolvePursuitMove { target }` for `state.players[player_idx]`.
pub fn apply_resolve_pursuit_move(
    state: &mut GameState,
    player_idx: usize,
    target: HexCoord,
) -> Result<PursuitMoveApplyOutcome, String> {
    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::PursuitMoveChoice(p)) => p,
        other => {
            state.players[player_idx].pending.active = other;
            return Err("ResolvePursuitMove: active pending is not PursuitMoveChoice".to_string());
        }
    };

    if !pending.candidate_hexes.contains(&target) {
        state.players[player_idx].pending.active = Some(ActivePending::PursuitMoveChoice(pending));
        return Err(format!(
            "ResolvePursuitMove: target {:?} is not in candidate_hexes",
            target
        ));
    }

    if let Some(p) = state
        .pursuing_enemies
        .iter_mut()
        .find(|p| p.id == pending.pursuer_id)
    {
        p.coord = target;
    }

    let resume_end_turn = pending.resume_end_turn;
    let deferred_action = pending.deferred_action;

    match advance_pursuit_movers(
        state,
        player_idx,
        pending.remaining_pursuer_ids,
        resume_end_turn,
        deferred_action.clone(),
        false,
        0,
    ) {
        PursuitResolutionOutcome::AwaitingMoveChoice { .. } => {
            Ok(PursuitMoveApplyOutcome::AwaitingNextChoice)
        }
        PursuitResolutionOutcome::NotApplicable | PursuitResolutionOutcome::Completed { .. } => {
            if !crate::cooperative_assault::is_turn_start_pending_deferred(state, player_idx) {
                state.players[player_idx]
                    .pending
                    .restore_stashed_turn_start_pending();
            }
            if resume_end_turn {
                Ok(PursuitMoveApplyOutcome::ResumeEndTurn)
            } else if let Some(action) = deferred_action {
                Ok(PursuitMoveApplyOutcome::DispatchDeferred(action))
            } else {
                Ok(PursuitMoveApplyOutcome::Done)
            }
        }
    }
}
