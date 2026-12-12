//! Faction token legal action enumeration.
//!
//! Emits deduplicated `UseFactionToken` (when implemented + timing allows) and
//! `DiscardFactionTokenForBonus` (`Fame` / `Influence` while interacting).

use std::collections::BTreeSet;

use mk_types::enums::FactionTokenDiscardBonus;
use mk_types::ids::FactionTokenId;
use mk_types::legal_action::LegalAction;
use mk_types::state::GameState;

use crate::faction_tokens::{
    can_discard_faction_token_for_bonus, can_use_faction_token_ability,
};

/// Enumerate all legal faction token actions for `player_idx`.
pub(super) fn enumerate_faction_token_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let unique_ids: BTreeSet<FactionTokenId> = state.players[player_idx]
        .faction_tokens
        .iter()
        .map(|t| t.token_id.clone())
        .collect();

    for token_id in unique_ids {
        if can_use_faction_token_ability(state, player_idx, &token_id) {
            actions.push(LegalAction::UseFactionToken {
                token_id: token_id.clone(),
            });
        }
        if can_discard_faction_token_for_bonus(state, player_idx, &token_id) {
            actions.push(LegalAction::DiscardFactionTokenForBonus {
                token_id: token_id.clone(),
                bonus: FactionTokenDiscardBonus::Fame,
            });
            actions.push(LegalAction::DiscardFactionTokenForBonus {
                token_id,
                bonus: FactionTokenDiscardBonus::Influence,
            });
        }
    }
}
