//! Shades of Tezla Faction Token core lifecycle helpers and action handlers.
//!
//! Covers shared token usability checks, atomic consumption (play-area removal,
//! same-name per-turn cooldown tracking, faction discard pile placement), ability
//! activation dispatch (`#527` hook), and free-action interaction discard for
//! `+1` Fame or `+3` Influence.

use mk_data::faction_tokens::{
    discard_faction_token, get_faction_token, FactionTokenPhaseRestriction,
    FACTION_TOKEN_INTERACTION_FAME, FACTION_TOKEN_INTERACTION_INFLUENCE,
};
use mk_types::enums::{Faction, FactionTokenDiscardBonus};
use mk_types::ids::FactionTokenId;
use mk_types::state::{GameState, PlayerFlags, PlayerState};

use crate::action_result::{ApplyError, ApplyResult};

/// Core usability check shared by ability activation and interaction discard:
///
/// - Player owns at least one copy of `token_id` that was NOT acquired this turn.
/// - Player has NOT already used/discarded a token with the same `token_id` this turn.
pub(crate) fn is_faction_token_usable_core(
    player: &PlayerState,
    token_id: &FactionTokenId,
) -> bool {
    !player.used_faction_tokens_this_turn.contains(token_id)
        && player
            .faction_tokens
            .iter()
            .any(|t| &t.token_id == token_id && !t.acquired_this_turn)
}

/// Whether `token_id` can currently be activated for its printed ability.
///
/// Always returns `false` while `def.is_implemented == false` (`#526` keeps
/// individual abilities unimplemented until `#527`).
pub(crate) fn can_use_faction_token_ability(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> bool {
    let Some(def) = get_faction_token(token_id.as_str()) else {
        return false;
    };
    if !def.is_implemented {
        return false;
    }
    if !is_faction_token_usable_core(&state.players[player_idx], token_id) {
        return false;
    }
    match def.phase_restriction {
        FactionTokenPhaseRestriction::None => true,
        FactionTokenPhaseRestriction::NoCombat => state.combat.is_none(),
        FactionTokenPhaseRestriction::CombatOnly => state.combat.is_some(),
    }
}

/// Whether `token_id` can be discarded as a free action while interacting for
/// `+1` Fame or `+3` Influence.
pub(crate) fn can_discard_faction_token_for_bonus(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> bool {
    if get_faction_token(token_id.as_str()).is_none() {
        return false;
    }
    if state.combat.is_some() {
        return false;
    }
    let player = &state.players[player_idx];
    player.flags.contains(PlayerFlags::IS_INTERACTING)
        && !player.flags.contains(PlayerFlags::IS_RESTING)
        && !player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
        && is_faction_token_usable_core(player, token_id)
}

/// Atomically consume one usable (`!acquired_this_turn`) copy of `token_id`:
/// validates registry membership, per-turn same-name cooldown, and ownership
/// before mutating play area, cooldown list, or faction discard pile.
pub(crate) fn consume_faction_token(
    state: &mut GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> Result<Faction, ApplyError> {
    let def = get_faction_token(token_id.as_str()).ok_or_else(|| {
        ApplyError::InternalError(format!("Unknown faction token: {}", token_id.as_str()))
    })?;

    let player = state.players.get(player_idx).ok_or_else(|| {
        ApplyError::InternalError(format!("Invalid player index: {player_idx}"))
    })?;

    if player.used_faction_tokens_this_turn.contains(token_id) {
        return Err(ApplyError::InternalError(format!(
            "Faction token '{}' already used this turn",
            token_id.as_str()
        )));
    }

    let owned_idx = player
        .faction_tokens
        .iter()
        .position(|t| &t.token_id == token_id && !t.acquired_this_turn)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "No usable copy of faction token '{}' available",
                token_id.as_str()
            ))
        })?;

    // Validation succeeded — apply mutations.
    let player = &mut state.players[player_idx];
    player.faction_tokens.remove(owned_idx);
    player.used_faction_tokens_this_turn.push(token_id.clone());
    discard_faction_token(&mut state.faction_tokens, token_id, def.faction);

    Ok(def.faction)
}

/// Execute `LegalAction::UseFactionToken`.
///
/// Validates ability eligibility before mutating state. Individual token
/// abilities are implemented in `#527`; `#526` validates and rejects unimplemented
/// activations cleanly.
pub(crate) fn apply_use_faction_token(
    state: &mut GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> Result<ApplyResult, ApplyError> {
    let Some(def) = get_faction_token(token_id.as_str()) else {
        return Err(ApplyError::InternalError(format!(
            "Unknown faction token: {}",
            token_id.as_str()
        )));
    };
    if !def.is_implemented {
        return Err(ApplyError::InternalError(format!(
            "Faction token ability '{}' is not yet implemented",
            token_id.as_str()
        )));
    }
    if !can_use_faction_token_ability(state, player_idx, token_id) {
        return Err(ApplyError::InternalError(format!(
            "Faction token '{}' cannot be used in current state",
            token_id.as_str()
        )));
    }

    consume_faction_token(state, player_idx, token_id)?;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Execute `LegalAction::DiscardFactionTokenForBonus`.
///
/// Free action while interacting: consumes one usable token copy and grants
/// `+1` Fame or `+3` Influence without setting turn-action or card-play flags.
pub(crate) fn apply_discard_faction_token_for_bonus(
    state: &mut GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
    bonus: FactionTokenDiscardBonus,
) -> Result<ApplyResult, ApplyError> {
    if !can_discard_faction_token_for_bonus(state, player_idx, token_id) {
        return Err(ApplyError::InternalError(format!(
            "Faction token '{}' cannot be discarded for bonus in current state",
            token_id.as_str()
        )));
    }

    consume_faction_token(state, player_idx, token_id)?;

    let player = &mut state.players[player_idx];
    match bonus {
        FactionTokenDiscardBonus::Fame => {
            player.fame += FACTION_TOKEN_INTERACTION_FAME;
        }
        FactionTokenDiscardBonus::Influence => {
            player.influence_points += FACTION_TOKEN_INTERACTION_INFLUENCE;
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}
