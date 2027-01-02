use mk_data::cards::{
    BANNER_CARD_IDS, CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_COURAGE, CARD_WOUND,
};
use mk_data::tactics::TACTIC_MANA_SEARCH;
use mk_types::enums::{GamePhase, RoundPhase, UnitState};
use mk_types::legal_action::LegalAction;
use mk_types::state::{GameState, PlayerFlags, PlayerState};

use crate::undo::UndoStack;

pub(super) fn enumerate_turn_options(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    let is_resting = player.flags.contains(PlayerFlags::IS_RESTING);
    let must_initiate_pvp = !crate::pvp::eligible_pvp_targets(state, player_idx).is_empty();

    // RotateMasterOfChaosFree — turn-start free clockwise advance when MoC was not used previous turn.
    if can_rotate_master_of_chaos_free(state, player_idx) {
        actions.push(LegalAction::RotateMasterOfChaosFree);
    }

    // ActivateTactic — before other options.
    if can_activate_tactic(state, player_idx) {
        actions.push(LegalAction::ActivateTactic);
    }

    // InitiateManaSearch — available if mana_search tactic selected + not used + rerollable dice exist.
    if can_initiate_mana_search(state, player_idx) {
        actions.push(LegalAction::InitiateManaSearch);
    }

    // Banner assignment (free action, not gated on HAS_TAKEN_ACTION).
    if !is_resting && state.combat.is_none() && !player.pending.has_active() {
        enumerate_banner_assignments(state, player_idx, actions);
    }

    // UseBannerCourage (free action: ready a spent unit with courage banner attached).
    if !is_resting && state.combat.is_none() && !player.pending.has_active() {
        enumerate_banner_courage(state, player_idx, actions);
    }

    // BeginPeacefulMomentHealing — enter the conversion loop from the healing window.
    if player.flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING)
        && !player.pending.has_active()
    {
        actions.push(LegalAction::BeginPeacefulMomentHealing);
    }

    // EndMovement — ONLY when the player has pursuing enemies and hasn't resolved Pursuit yet.
    if crate::pursuit::has_pursuers_for_player(state, player_idx)
        && !player
            .flags
            .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN)
        && !is_resting
        && state.combat.is_none()
        && !player.pending.has_active()
    {
        actions.push(LegalAction::EndMovement);
    }

    // Category 9: EndTurn — available after playing a card, resting, or completing combat.
    // Rule 5a exception: if hand is empty but deed deck has cards, EndTurn is
    // available even without playing/discarding a card.
    let rule_5a_exception = player.hand.is_empty() && !player.deck.is_empty();
    if !is_resting
        && !player.pending.has_active()
        && !must_initiate_pvp
        && (rule_5a_exception
            || player
                .flags
                .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN)
            || player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
            || player.flags.contains(PlayerFlags::HAS_COMBATTED_THIS_TURN)
            || player
                .flags
                .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN))
    {
        actions.push(LegalAction::EndTurn);
    }

    // AnnounceEndOfRound — multiplayer only, start of turn only, once per round, deck empty.
    if validate_announce_end_of_round(state, player_idx).is_ok() {
        actions.push(LegalAction::AnnounceEndOfRound);
    }

    // Category 10: DeclareRest.
    // Resting is a turn mode (Rulebook §5 & §7), not a site action: sharing a hex only
    // blocks rest when an eligible PvP target requires combat.
    if !player.flags.contains(PlayerFlags::IS_INTERACTING)
        && crate::action_pipeline::declare_rest_violation(state, player_idx).is_none()
    {
        actions.push(LegalAction::DeclareRest);
    }

    // Category 11: CompleteRest — one per discardable card.
    if is_resting {
        let has_non_wound = player
            .hand
            .iter()
            .any(|c| c.as_str() != CARD_WOUND);

        if player.hand.is_empty() {
            // Empty hand edge case.
            actions.push(LegalAction::CompleteRest {
                discard_hand_index: None,
            });
        } else if has_non_wound {
            // Standard rest: one CompleteRest per non-wound card.
            for (i, card_id) in player.hand.iter().enumerate() {
                if card_id.as_str() != CARD_WOUND {
                    actions.push(LegalAction::CompleteRest {
                        discard_hand_index: Some(i),
                    });
                }
            }
        } else {
            // Slow recovery: hand is all wounds — one per wound.
            for i in 0..player.hand.len() {
                actions.push(LegalAction::CompleteRest {
                    discard_hand_index: Some(i),
                });
            }
        }
    }

    // Category 12: Undo.
    if undo.can_undo() {
        actions.push(LegalAction::Undo);
    }
}

/// Whether `player_idx` is still at the start of their turn (after any §1e before-turn
/// effects such as Village Plunder, Sparing Power, Preparation, Midnight Meditation, or
/// Motivation skills, and before any turn-committing action).
pub(crate) fn is_at_turn_start(state: &GameState, player_idx: usize) -> bool {
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    // WHY: Do not check `tactic_state.mana_search_used_this_turn` here; regular-turn
    // `InitiateManaSearch` sets `HAS_LEFT_TURN_START`, while Partial PvP pre-attendance
    // Mana Search intentionally carries `mana_search_used_this_turn = true` into the
    // defender's regular turn (matching `SPARING_POWER_USED_THIS_TURN` / `HAS_PLUNDERED_THIS_TURN`).
    !player.flags.intersects(
        PlayerFlags::HAS_LEFT_TURN_START
            | PlayerFlags::HAS_MOVED_THIS_TURN
            | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::HAS_COMBATTED_THIS_TURN
            | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
            | PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN
            | PlayerFlags::IS_RESTING
            | PlayerFlags::HAS_RESTED_THIS_TURN
            | PlayerFlags::IS_INTERACTING
            | PlayerFlags::DISCARDED_CARD_THIS_TURN
            | PlayerFlags::IS_PEACEFUL_MOMENT_HEALING
            | PlayerFlags::USED_MANA_FROM_SOURCE
            | PlayerFlags::PURSUIT_RESOLVED_THIS_TURN
            | PlayerFlags::MOVEMENT_ENDED_THIS_TURN
            | PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT,
    ) && !player.tactic_state.extra_turn_pending
        && player.used_die_ids.is_empty()
        && player.mana_used_this_turn.is_empty()
        && player.skill_cooldowns.used_this_turn.is_empty()
        && player.used_faction_tokens_this_turn.is_empty()
        && player.cards_played_this_turn == 0
        && player.play_area.is_empty()
        && player.maze_entry.is_none()
}

/// Single-source validation for `LegalAction::AnnounceEndOfRound` shared across
/// `turn_options`, `legal_actions::mod`, and `action_pipeline::turn_flow`.
pub(crate) fn validate_announce_end_of_round(
    state: &GameState,
    player_idx: usize,
) -> Result<(), &'static str> {
    let Some(player) = state.players.get(player_idx) else {
        return Err("AnnounceEndOfRound: invalid player index");
    };
    // WHY: Check Step 8 and flipped Round Order token before turn-start flags so
    // callers and tests receive the specific Rulebook 2d / Step 8 prohibition error.
    if state.pending_cooperative_assault_end_turn.is_some()
        || player
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(
            "AnnounceEndOfRound: forbidden with flipped Round Order token or during cooperative Step 8",
        );
    }
    if player.flags.contains(PlayerFlags::ELIMINATED) {
        return Err("AnnounceEndOfRound: eliminated player cannot announce end of round");
    }
    if state.phase != GamePhase::Round
        || state.round_phase != RoundPhase::PlayerTurns
        || state.game_ended
    {
        return Err("AnnounceEndOfRound: only allowed during PlayerTurns in an active round");
    }
    if !super::is_active_player(state, player_idx) {
        return Err("AnnounceEndOfRound: only the active player may announce end of round");
    }
    if super::immediate_blocking_pending_player_idx(state).is_some() {
        return Err("AnnounceEndOfRound: cannot announce while a blocking pending choice is active");
    }
    if crate::end_turn::active_player_count(state) <= 1 {
        return Err("AnnounceEndOfRound: requires more than one active player");
    }
    if state.end_of_round_announced_by.is_some() {
        return Err("AnnounceEndOfRound: end of round has already been announced");
    }
    if state.combat.is_some() || state.pvp_combat.is_some() {
        return Err("AnnounceEndOfRound: cannot announce during combat");
    }
    if state.pending_volkare_attack.is_some()
        || state.pending_ghostly_attack.is_some()
        || state.pending_cooperative_assault.is_some()
        || state.cooperative_assault.is_some()
        || state.pending_volkare_coop.is_some()
    {
        return Err("AnnounceEndOfRound: cannot announce while a pending interaction is active");
    }
    if player.pending.has_active() {
        return Err("AnnounceEndOfRound: cannot announce while a pending choice is active");
    }
    if player.has_immediate_spend_mana() {
        return Err("AnnounceEndOfRound: must spend immediate mana first");
    }
    if !player.deck.is_empty() {
        return Err("AnnounceEndOfRound: deed deck must be empty");
    }
    if !is_at_turn_start(state, player_idx) {
        return Err("AnnounceEndOfRound: only allowed at the start of your turn");
    }
    Ok(())
}

pub(crate) fn can_rotate_master_of_chaos_free(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    state.round_phase == mk_types::enums::RoundPhase::PlayerTurns
        && state.combat.is_none()
        && state.pending_cooperative_assault_end_turn.is_none()
        && player
            .master_of_chaos_state
            .as_ref()
            .is_some_and(|m| m.free_rotate_available)
        && !player.flags.intersects(
            PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT
                | PlayerFlags::IS_INTERACTING
                | PlayerFlags::IS_RESTING
                | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::HAS_MOVED_THIS_TURN
                | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
                | PlayerFlags::HAS_COMBATTED_THIS_TURN
                | PlayerFlags::HAS_RESTED_THIS_TURN
                | PlayerFlags::DISCARDED_CARD_THIS_TURN
                | PlayerFlags::IS_PEACEFUL_MOMENT_HEALING,
        )
        && player.skill_cooldowns.used_this_turn.is_empty()
}

/// Returns true when the player holds unflipped `Midnight Meditation`, has not
/// moved or taken an action this turn, and has at least one card in hand.
pub(crate) fn can_activate_midnight_meditation(player: &PlayerState) -> bool {
    !player.flags.contains(PlayerFlags::TACTIC_FLIPPED)
        && player.selected_tactic.as_ref().map(|t| t.as_str())
            == Some(mk_data::tactics::TACTIC_MIDNIGHT_MEDITATION)
        && !player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        && !player.flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN)
        && !player.hand.is_empty()
}

pub(super) fn can_activate_tactic(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    if player.flags.contains(PlayerFlags::TACTIC_FLIPPED) {
        return false;
    }
    match player.selected_tactic.as_ref().map(|t| t.as_str()) {
        Some(mk_data::tactics::TACTIC_THE_RIGHT_MOMENT) => {
            state.end_of_round_announced_by.is_none()
                && !crate::cooperative_assault::is_extra_turn_forbidden(state, player_idx)
        }
        Some(mk_data::tactics::TACTIC_LONG_NIGHT) => crate::end_turn::can_activate_long_night(player),
        Some(mk_data::tactics::TACTIC_MIDNIGHT_MEDITATION) => {
            can_activate_midnight_meditation(player)
        }
        _ => false,
    }
}

pub(super) fn can_initiate_mana_search(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];

    // Must have "mana_search" selected and not used this turn
    if player.selected_tactic.as_ref().map(|t| t.as_str()) != Some(TACTIC_MANA_SEARCH) {
        return false;
    }
    if player.tactic_state.mana_search_used_this_turn {
        return false;
    }
    if player.flags.contains(PlayerFlags::TACTIC_FLIPPED) {
        return false;
    }
    // Rule: "Once per turn, before you use mana from the Source, ..."
    if player.flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE)
        || !player.used_die_ids.is_empty()
    {
        return false;
    }

    // At least one rerollable die must exist
    state.source.dice.iter().any(|die| {
        crate::mana::is_in_source(state, die)
            && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die)
    })
}

/// Enumerate AssignBanner actions for banner cards in hand × eligible units.
pub(super) fn enumerate_banner_assignments(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    if player.units.is_empty() {
        return;
    }

    let banners_full = player.attached_banners.is_full();
    for (hand_index, card_id) in player.hand.iter().enumerate() {
        if !BANNER_CARD_IDS.contains(&card_id.as_str()) {
            continue;
        }
        // For each unit that doesn't already have this banner attached
        for unit in &player.units {
            if !crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                state,
                player_idx,
                unit.instance_id.as_str(),
            ) {
                continue;
            }
            if card_id.as_str() == CARD_BANNER_OF_COMMAND
                && !crate::commerce::can_assign_banner_of_command_to_unit(
                    player,
                    &unit.instance_id,
                )
            {
                continue;
            }
            let already_attached = player
                .attached_banners
                .iter()
                .any(|b| b.banner_id == *card_id && b.unit_instance_id == unit.instance_id);
            let replaces_existing = player
                .attached_banners
                .iter()
                .any(|b| b.unit_instance_id == unit.instance_id);
            if replaces_existing
                && !crate::commerce::banner_replacement_keeps_command_limit(
                    player,
                    &unit.instance_id,
                )
            {
                continue;
            }
            if !already_attached && (replaces_existing || !banners_full) {
                actions.push(LegalAction::AssignBanner {
                    hand_index,
                    card_id: card_id.clone(),
                    unit_instance_id: unit.instance_id.clone(),
                });
            }
        }
    }
}

/// Enumerate UseBannerCourage for spent units with unused courage banner.
pub(super) fn enumerate_banner_courage(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    for banner in &player.attached_banners {
        if crate::action_pipeline::effective_banner_id(player, banner) != CARD_BANNER_OF_COURAGE
            || banner.is_used_this_round
        {
            continue;
        }
        if !crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
            state,
            player_idx,
            banner.unit_instance_id.as_str(),
        ) {
            continue;
        }
        // Find the attached unit — must be Spent
        if let Some(unit) = player.units.iter().find(|u| u.instance_id == banner.unit_instance_id) {
            if unit.state == UnitState::Spent {
                actions.push(LegalAction::UseBannerCourage {
                    unit_instance_id: banner.unit_instance_id.clone(),
                });
            }
        }
    }
}
