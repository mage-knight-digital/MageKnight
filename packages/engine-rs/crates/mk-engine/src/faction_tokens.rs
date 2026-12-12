//! Shades of Tezla Faction Token core lifecycle helpers and action handlers.
//!
//! Covers single-point discardability checks, atomic token consumption (play-area
//! removal, same-name per-turn cooldown tracking, faction discard pile placement),
//! `#527` ability stub rejection, and free-action interaction discard for
//! `+1` Fame or `+3` Influence.

use mk_data::faction_tokens::{
    get_faction_token, FACTION_TOKEN_INTERACTION_FAME, FACTION_TOKEN_INTERACTION_INFLUENCE,
};
use mk_data::pile_helpers::TokenPileStore;
use mk_types::enums::{Faction, FactionTokenDiscardBonus};
use mk_types::ids::FactionTokenId;
use mk_types::state::{GameState, PlayerFlags};

use crate::action_result::{ApplyError, ApplyResult};

/// Validate and locate one usable (`!acquired_this_turn`) copy of `token_id`
/// for interaction discard:
///
/// - Player is outside combat, `IS_INTERACTING`, and not resting/rested.
/// - `token_id` is not already in `used_faction_tokens_this_turn`.
/// - `token_id` exists in the faction token registry.
/// - Player owns at least one copy of `token_id` with `!acquired_this_turn`.
fn find_discardable_faction_token(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> Option<(usize, Faction)> {
    if state.combat.is_some() {
        return None;
    }
    let player = state.players.get(player_idx)?;
    if !player.flags.contains(PlayerFlags::IS_INTERACTING)
        || player.flags.contains(PlayerFlags::IS_RESTING)
        || player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
        || player.used_faction_tokens_this_turn.contains(token_id)
    {
        return None;
    }
    let def = get_faction_token(token_id.as_str())?;
    let owned_idx = player
        .faction_tokens
        .iter()
        .position(|t| &t.token_id == token_id && !t.acquired_this_turn)?;
    Some((owned_idx, def.faction))
}

/// Whether `token_id` can be discarded as a free action while interacting for
/// `+1` Fame or `+3` Influence.
pub(crate) fn can_discard_faction_token_for_bonus(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> bool {
    find_discardable_faction_token(state, player_idx, token_id).is_some()
}

/// Execute `LegalAction::UseFactionToken`.
///
/// Individual token abilities are implemented in `#527`; `#526` keeps the action
/// variant plumbed and rejects activations cleanly.
pub(crate) fn apply_use_faction_token(
    _state: &mut GameState,
    _player_idx: usize,
    token_id: &FactionTokenId,
) -> Result<ApplyResult, ApplyError> {
    Err(ApplyError::InternalError(format!(
        "Faction token '{}' ability is not yet implemented",
        token_id.as_str()
    )))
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
    let Some((owned_idx, faction)) =
        find_discardable_faction_token(state, player_idx, token_id)
    else {
        return Err(ApplyError::InternalError(format!(
            "Faction token '{}' cannot be discarded for bonus in current state",
            token_id.as_str()
        )));
    };

    let player = &mut state.players[player_idx];
    player.faction_tokens.remove(owned_idx);
    player.used_faction_tokens_this_turn.push(token_id.clone());
    match bonus {
        FactionTokenDiscardBonus::Fame => {
            player.fame += FACTION_TOKEN_INTERACTION_FAME;
        }
        FactionTokenDiscardBonus::Influence => {
            player.influence_points += FACTION_TOKEN_INTERACTION_INFLUENCE;
        }
    }
    state.faction_tokens.discard_token(faction, token_id);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}
