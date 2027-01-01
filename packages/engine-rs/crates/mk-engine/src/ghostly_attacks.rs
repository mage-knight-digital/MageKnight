//! Lost Legion "Slowing Down the Leader — Ghostly Attacks" catch-up variant (`#505`).

use mk_data::pile_helpers::TokenPileStore;
use mk_types::enums::{CombatContext, EnemyColor};
use mk_types::ids::EnemyTokenId;
use mk_types::legal_action::GhostlyAttackDecision;
use mk_types::pending::{ActivePending, PendingGhostlyAttackChoice};
use mk_types::rng::RngState;
use mk_types::state::{
    EnemyTokenPiles, GameState, GhostlyAttackPhase, GhostlyAttackTrigger, GhostlyAttacksState,
    PendingGhostlyAttack, PlayerFlags,
};

use crate::action_pipeline::{ApplyError, ApplyResult};
use crate::combat::{self, CombatEnemyEntry, EnterCombatOptions};

/// Initialize the face-down Fame track Ghostly Attack tokens for a competitive multiplayer game.
///
/// Returns `None` without consuming `rng` when the variant is disabled or `player_count < 2`.
pub fn init_ghostly_attacks(
    enabled: bool,
    player_count: usize,
    enemy_tokens: &mut EnemyTokenPiles,
    rng: &mut RngState,
) -> Option<GhostlyAttacksState> {
    if !enabled || player_count < 2 {
        return None;
    }
    let brown_token = enemy_tokens.draw_token(EnemyColor::Brown, rng);
    let red_token = enemy_tokens.draw_token(EnemyColor::Red, rng);
    Some(GhostlyAttacksState {
        brown_token,
        red_token,
        ..GhostlyAttacksState::default()
    })
}

/// Evaluate which Ghostly Attack tier (if any) triggers when `player_idx` reaches `new_level`.
///
/// Compares `new_level.max(1)` against all other active players (floored at level 1):
/// - `d_all = my_level.saturating_sub(max_other)`
/// - `d_last = my_level.saturating_sub(min_other)`
/// - `Both` if `d_all >= 4 || d_last >= 5`
/// - `Red` if `d_all >= 3 || d_last >= 4`
/// - `Brown` if `d_all >= 2 || d_last >= 3`
pub fn evaluate_trigger_for_level(
    state: &GameState,
    player_idx: usize,
    new_level: u32,
) -> Option<GhostlyAttackTrigger> {
    state.ghostly_attacks.as_ref()?;
    if state.players.len() < 2 {
        return None;
    }

    let mut max_other = 0u32;
    let mut min_other = u32::MAX;
    let mut found_other = false;
    for (idx, player) in state.players.iter().enumerate() {
        if idx == player_idx || player.flags.contains(PlayerFlags::ELIMINATED) {
            continue;
        }
        let lvl = player.level.max(1);
        max_other = max_other.max(lvl);
        min_other = min_other.min(lvl);
        found_other = true;
    }
    if !found_other {
        return None;
    }

    let my_level = new_level.max(1);
    let d_all = my_level.saturating_sub(max_other);
    let d_last = my_level.saturating_sub(min_other);

    if d_all >= 4 || d_last >= 5 {
        Some(GhostlyAttackTrigger::Both)
    } else if d_all >= 3 || d_last >= 4 {
        Some(GhostlyAttackTrigger::Red)
    } else if d_all >= 2 || d_last >= 3 {
        Some(GhostlyAttackTrigger::Brown)
    } else {
        None
    }
}

/// Record the highest Ghostly Attack trigger earned by `player_idx` this turn without
/// revealing or drawing hidden tokens yet (deferred to end-of-turn for undo safety).
pub(crate) fn record_level_up_trigger(state: &mut GameState, player_idx: usize, new_level: u32) {
    let Some(trigger) = evaluate_trigger_for_level(state, player_idx, new_level) else {
        return;
    };
    if let Some(ref mut ga) = state.ghostly_attacks {
        ga.pending_turn_triggers
            .entry(player_idx)
            .and_modify(|existing| *existing = (*existing).max(trigger))
            .or_insert(trigger);
    }
}

/// Reveal any Ghostly Attack token(s) triggered by `player_idx` during their turn,
/// immediately replenish the Fame track from `state.enemy_tokens`, and queue the
/// revealed token(s) to attack before `player_idx`'s next turn.
pub(crate) fn reveal_and_replenish_for_player(state: &mut GameState, player_idx: usize) {
    let Some(ref mut ga) = state.ghostly_attacks else {
        return;
    };
    let Some(trigger) = ga.pending_turn_triggers.remove(&player_idx) else {
        return;
    };

    let mut revealed: Vec<EnemyTokenId> = Vec::new();
    if matches!(
        trigger,
        GhostlyAttackTrigger::Brown | GhostlyAttackTrigger::Both
    ) {
        if let Some(token) = ga.brown_token.take() {
            revealed.push(token);
        }
        ga.brown_token = state
            .enemy_tokens
            .draw_token(EnemyColor::Brown, &mut state.rng);
    }
    if matches!(
        trigger,
        GhostlyAttackTrigger::Red | GhostlyAttackTrigger::Both
    ) {
        if let Some(token) = ga.red_token.take() {
            revealed.push(token);
        }
        ga.red_token = state
            .enemy_tokens
            .draw_token(EnemyColor::Red, &mut state.rng);
    }
    if !revealed.is_empty() {
        ga.queued_attacks
            .entry(player_idx)
            .or_default()
            .extend(revealed);
    }
}

/// Active player owning the current Ghostly Attack prompt or combat, if any.
pub(crate) fn ghostly_attack_active_player(state: &GameState) -> Option<usize> {
    state
        .pending_ghostly_attack
        .as_ref()
        .map(|a| a.target_player_idx)
}

/// Trigger any revealed Ghostly Attack queued for `player_idx` immediately before their turn slot.
///
/// Returns `true` when `state.pending_ghostly_attack` and `ActivePending::GhostlyAttack`
/// were installed.
pub(crate) fn maybe_trigger_for_turn_slot(
    state: &mut GameState,
    player_idx: usize,
    turn_slot_initialized: bool,
) -> bool {
    if state.pending_ghostly_attack.is_some()
        || state.players.get(player_idx).is_none_or(|p| {
            p.flags.contains(PlayerFlags::ELIMINATED)
                || p.pending
                    .active
                    .as_ref()
                    .is_some_and(|pending| !pending.is_turn_start_tactic())
        })
    {
        return false;
    }

    let token_ids = {
        let Some(ref mut ga) = state.ghostly_attacks else {
            return false;
        };
        match ga.queued_attacks.remove(&player_idx) {
            Some(ids) if !ids.is_empty() => ids,
            _ => return false,
        }
    };

    let player = &mut state.players[player_idx];
    let stashed_turn_start_pending = if player
        .pending
        .active
        .as_ref()
        .is_some_and(ActivePending::is_turn_start_tactic)
    {
        player.pending.active.take()
    } else {
        None
    };
    let token_already_flipped = player
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    state.pending_ghostly_attack = Some(PendingGhostlyAttack {
        target_player_idx: player_idx,
        token_ids: token_ids.clone(),
        phase: GhostlyAttackPhase::AwaitingResponse,
        turn_slot_initialized,
        stashed_turn_start_pending,
    });
    player.pending.active = Some(ActivePending::GhostlyAttack(PendingGhostlyAttackChoice {
        token_ids,
        token_already_flipped,
    }));
    true
}

/// Resolve the player's `FullTurn` vs. `LimitedCombat` response to a pending Ghostly Attack.
pub(crate) fn apply_resolve_ghostly_attack(
    state: &mut GameState,
    player_idx: usize,
    decision: GhostlyAttackDecision,
) -> Result<ApplyResult, ApplyError> {
    let (token_ids, turn_slot_initialized) = {
        let attack = state.pending_ghostly_attack.as_ref().ok_or_else(|| {
            ApplyError::InternalError("ResolveGhostlyAttack with no pending ghostly attack".into())
        })?;
        if attack.target_player_idx != player_idx {
            return Err(ApplyError::InternalError(
                "ResolveGhostlyAttack: wrong target player".into(),
            ));
        }
        if attack.phase != GhostlyAttackPhase::AwaitingResponse {
            return Err(ApplyError::InternalError(
                "ResolveGhostlyAttack: attack already resolved".into(),
            ));
        }
        (attack.token_ids.clone(), attack.turn_slot_initialized)
    };

    let player = state
        .players
        .get(player_idx)
        .ok_or_else(|| ApplyError::InternalError("ResolveGhostlyAttack: invalid player".into()))?;
    if !matches!(player.pending.active, Some(ActivePending::GhostlyAttack(_))) {
        return Err(ApplyError::InternalError(
            "ResolveGhostlyAttack: missing GhostlyAttack pending".into(),
        ));
    }
    if decision == GhostlyAttackDecision::FullTurn
        && player
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "ResolveGhostlyAttack: Round Order token already flipped".into(),
        ));
    }

    let entries: Vec<CombatEnemyEntry> = token_ids
        .into_iter()
        .map(|token_id| CombatEnemyEntry::encounter_only(token_id, false))
        .collect();
    let options = EnterCombatOptions {
        units_allowed: true,
        night_mana_rules: false,
        combat_context: CombatContext::GhostlyAttack,
        ..Default::default()
    };
    // Validate and install combat before mutating pending/turn flags so errors leave state intact.
    combat::execute_enter_combat_entries(state, player_idx, &entries, false, None, options)
        .map_err(|err| ApplyError::InternalError(format!("Ghostly Attack combat: {err:?}")))?;

    state.players[player_idx].pending.active = None;
    match decision {
        GhostlyAttackDecision::FullTurn => {
            if !turn_slot_initialized {
                crate::end_turn::start_player_turn(state, player_idx);
            } else {
                crate::end_turn::grant_mana_claim_sustained_tokens(state, player_idx);
                crate::end_turn::apply_turn_start_site_mana(state, player_idx);
            }
            crate::end_turn::maybe_offer_sparing_power(state, player_idx);
            state
                .pending_ghostly_attack
                .as_mut()
                .expect("validated pending ghostly attack")
                .phase = GhostlyAttackPhase::InFullTurn;
        }
        GhostlyAttackDecision::LimitedCombat => {
            state.players[player_idx]
                .flags
                .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
            state
                .pending_ghostly_attack
                .as_mut()
                .expect("validated pending ghostly attack")
                .phase = GhostlyAttackPhase::InLimitedCombat;
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}
