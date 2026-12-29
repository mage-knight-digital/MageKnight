use mk_data::cards::CARD_WOUND;
use mk_types::state::{GameState, PlayerFlags, PlayerState};

/// Check if player must slow recover (hand is all wounds, deck empty).
pub(crate) fn must_slow_recover(player: &PlayerState) -> bool {
    !player.hand.is_empty()
        && player.hand.iter().all(|c| c.as_str() == CARD_WOUND)
        && player.deck.is_empty()
}

/// Check if hand contains only wounds (no playable cards).
/// Unlike `must_slow_recover`, this is true regardless of deck state.
pub(super) fn hand_is_all_wounds(player: &PlayerState) -> bool {
    !player.hand.is_empty()
        && player.hand.iter().all(|c| c.as_str() == CARD_WOUND)
}

/// Check if the player must forfeit or announce end of round (empty hand and deck
/// before meeting the minimum turn requirement, outside combat, resting, Volkare
/// attack decision, and cooperative Step 8).
pub(crate) fn must_forfeit_or_announce(state: &GameState, player: &PlayerState) -> bool {
    player.hand.is_empty()
        && player.deck.is_empty()
        && !player.has_immediate_spend_mana()
        && !player.flags.intersects(
            PlayerFlags::IS_RESTING
                | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
                | PlayerFlags::HAS_RESTED_THIS_TURN
                | PlayerFlags::HAS_COMBATTED_THIS_TURN
                | PlayerFlags::DISCARDED_CARD_THIS_TURN,
        )
        && state.combat.is_none()
        && state.pvp_combat.is_none()
        && state.pending_volkare_attack.is_none()
        && state.pending_ghostly_attack.is_none()
        && state.pending_cooperative_assault_end_turn.is_none()
}

/// Check if an all-wounds hand restricts the turn to slow/normal recovery and
/// card-drawing skills (Rulebook: no non-wound playable card before acting/resting).
pub(crate) fn all_wounds_blocks_turn(state: &GameState, player: &PlayerState) -> bool {
    hand_is_all_wounds(player)
        && !player.has_immediate_spend_mana()
        && !player.flags.intersects(
            PlayerFlags::IS_RESTING
                | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
                | PlayerFlags::HAS_RESTED_THIS_TURN
                | PlayerFlags::HAS_COMBATTED_THIS_TURN
                | PlayerFlags::DISCARDED_CARD_THIS_TURN,
        )
        && state.combat.is_none()
}
