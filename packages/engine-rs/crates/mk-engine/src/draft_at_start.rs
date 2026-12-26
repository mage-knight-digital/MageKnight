//! Variant: Drafting at the Start (Deck Building, `#493`).
//!
//! Pre-game 3-round pick-and-pass Advanced Action draft before map tiles, mana
//! source dice, and offers are revealed, plus end-of-Day-round insertion of one
//! drafted card into each player's deed deck before shuffling and drawing.

use mk_data::offers::{
    all_advanced_action_ids, create_spell_deck_and_offer_excluding, AA_OFFER_SIZE,
};
use mk_data::unit_offers::create_unit_deck_and_offer_with_options;
use mk_types::enums::RoundPhase;
use mk_types::ids::CardId;
use mk_types::pending::ActivePending;
use mk_types::state::{GameState, InitialAaDraftState};

use crate::action_pipeline::{ApplyError, ApplyResult};

/// Cards dealt to each human player at the start of the pre-game AA draft.
pub const INITIAL_DRAFT_HAND_SIZE: usize = 4;

/// Number of pick-and-pass rounds (cards each player sets aside secretly).
pub const INITIAL_DRAFT_PICKS_PER_PLAYER: u8 = 3;

/// Initialize the pre-game AA pick-and-pass draft from the full 44-card AA deck.
///
/// Must be called while `source.dice`, `offers`, `spell_deck`, `unit_deck`, and
/// `elite_unit_deck` are still empty so no map/offer/die information is revealed
/// before players complete their 3 picks.
pub fn init_initial_aa_draft(state: &mut GameState) {
    let mut aa_deck: Vec<CardId> = all_advanced_action_ids()
        .into_iter()
        .map(CardId::from)
        .collect();
    state.rng.shuffle(&mut aa_deck);

    let player_count = state.players.len();
    let mut hands = Vec::with_capacity(player_count);
    for _ in 0..player_count {
        let hand_len = INITIAL_DRAFT_HAND_SIZE.min(aa_deck.len());
        hands.push(aa_deck.drain(..hand_len).collect());
    }

    state.decks.advanced_action_deck = aa_deck;
    state.initial_aa_draft = Some(InitialAaDraftState {
        hands,
        round: 0,
        current_drafter_idx: 0,
        place_initial_tiles_on_finish: false,
    });
    if let Some(first) = state.players.first_mut() {
        first.pending.active = Some(ActivePending::InitialAaDraft);
    }
}

/// Apply one pick during the pre-game AA draft, passing remaining cards clockwise
/// after each round and revealing board/dice/offers once all 3 rounds finish.
pub(crate) fn apply_resolve_initial_aa_draft(
    state: &mut GameState,
    player_idx: usize,
    selection_index: usize,
) -> Result<ApplyResult, ApplyError> {
    if state.round_phase != RoundPhase::TacticsSelection {
        return Err(ApplyError::InternalError(
            "ResolveInitialAaDraft: not in TacticsSelection phase".into(),
        ));
    }
    if !matches!(
        state.players.get(player_idx).and_then(|p| p.pending.active.as_ref()),
        Some(ActivePending::InitialAaDraft)
    ) {
        return Err(ApplyError::InternalError(
            "ResolveInitialAaDraft: no active InitialAaDraft pending".into(),
        ));
    }
    let Some(ref draft) = state.initial_aa_draft else {
        return Err(ApplyError::InternalError(
            "ResolveInitialAaDraft: no active initial_aa_draft state".into(),
        ));
    };
    if player_idx != draft.current_drafter_idx {
        return Err(ApplyError::InternalError(format!(
            "ResolveInitialAaDraft: expected drafter {}, got {player_idx}",
            draft.current_drafter_idx
        )));
    }
    let hand_len = draft.hands.get(player_idx).map_or(0, Vec::len);
    if selection_index >= hand_len {
        return Err(ApplyError::InternalError(format!(
            "ResolveInitialAaDraft: selection_index {selection_index} out of range (len {hand_len})"
        )));
    }

    let draft = state
        .initial_aa_draft
        .as_mut()
        .expect("validated present above");
    let chosen = draft.hands[player_idx].remove(selection_index);
    state.players[player_idx].drafted_aa_cards.push(chosen);
    state.players[player_idx].pending.active = None;

    draft.current_drafter_idx += 1;
    let player_count = state.players.len();
    if draft.current_drafter_idx < player_count {
        let next_idx = draft.current_drafter_idx;
        state.players[next_idx].pending.active = Some(ActivePending::InitialAaDraft);
    } else if draft.round + 1 < INITIAL_DRAFT_PICKS_PER_PLAYER {
        // Clockwise pass along `turn_order` (player 0 -> player 1 -> ... -> player 0).
        // In 1-player solo mode this is a no-op self-pass.
        draft.hands.rotate_right(1);
        draft.round += 1;
        draft.current_drafter_idx = 0;
        state.players[0].pending.active = Some(ActivePending::InitialAaDraft);
    } else {
        finish_initial_aa_draft(state);
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Complete the pre-game AA draft: reshuffle unpicked cards into the AA deck,
/// reveal AA/Spell/Unit offers, roll the Mana Source, place deferred initial
/// tiles, refresh Volkare unit marks, and promote any deferred setup level-ups.
fn finish_initial_aa_draft(state: &mut GameState) {
    let Some(draft) = state.initial_aa_draft.take() else {
        return;
    };

    for hand in draft.hands {
        state.decks.advanced_action_deck.extend(hand);
    }
    state.rng.shuffle(&mut state.decks.advanced_action_deck);

    let aa_offer_len = AA_OFFER_SIZE.min(state.decks.advanced_action_deck.len());
    state.offers.advanced_actions = state
        .decks
        .advanced_action_deck
        .drain(..aa_offer_len)
        .collect();

    let player_count = state.players.len();
    let require_all_basic = state
        .scenario_config
        .day_night_sequence
        .rerolls_initial_special_mana();
    state.source = crate::setup::create_mana_source(
        player_count as u32,
        state.scenario_config.extra_source_dice,
        state.time_of_day,
        require_all_basic,
        &mut state.rng,
    );

    let (spell_deck, spell_offer) = create_spell_deck_and_offer_excluding(
        &mut state.rng,
        crate::setup::scenario_excluded_spells(&state.scenario_config),
    );
    state.decks.spell_deck = spell_deck;
    state.offers.spells = spell_offer;

    let (unit_deck, elite_unit_deck, unit_offer) = create_unit_deck_and_offer_with_options(
        &mut state.rng,
        player_count,
        (&state.scenario_config).into(),
    );
    state.decks.unit_deck = unit_deck;
    state.decks.elite_unit_deck = elite_unit_deck;
    state.offers.units = unit_offer;

    // Re-apply Volkare indecisive/fearful crystal marks now that unit offers exist.
    crate::volkare::refresh_indecisive_unit_marks(state);

    if draft.place_initial_tiles_on_finish {
        crate::setup::place_initial_tiles(state);
    }

    // If Dungeon Lords secret-site placement is active, it promotes LevelUpRewards
    // once all initial secret sites are placed; otherwise promote now for #546.
    let has_secret_site_pending = crate::dungeon_lords::secret_site_pending_player_idx(state).is_some();
    if !has_secret_site_pending {
        for player in &mut state.players {
            if crate::end_turn::promote_level_up_reward(player) {
                break;
            }
        }
    }
}

/// Start end-of-Day-round drafted AA insertion for `player_idx`.
///
/// Auto-inserts when exactly 1 drafted card remains (skipping a trivial 1-option
/// modal); prompts with `ActivePending::DraftedAaDeckInsert` when 2+ remain;
/// otherwise finishes shuffling, drawing, and queueing `UnitMaintenance`.
pub(crate) fn begin_drafted_aa_insert_or_draw(state: &mut GameState, player_idx: usize) {
    match state.players[player_idx].drafted_aa_cards.len() {
        0 => crate::end_turn::finish_player_round_draw_and_maintenance(state, player_idx),
        1 => {
            let card = state.players[player_idx].drafted_aa_cards.remove(0);
            state.players[player_idx].deck.push(card);
            crate::end_turn::finish_player_round_draw_and_maintenance(state, player_idx);
        }
        _ => {
            state.players[player_idx].pending.active = Some(ActivePending::DraftedAaDeckInsert);
        }
    }
}

/// Insert the chosen set-aside drafted AA into `player.deck` and complete round draw
/// and `UnitMaintenance` queueing.
pub(crate) fn apply_resolve_drafted_aa_insert(
    state: &mut GameState,
    player_idx: usize,
    selection_index: usize,
) -> Result<ApplyResult, ApplyError> {
    if state.round_phase != RoundPhase::TacticsSelection {
        return Err(ApplyError::InternalError(
            "ResolveDraftedAaInsert: not in TacticsSelection phase".into(),
        ));
    }
    if !matches!(
        state.players.get(player_idx).and_then(|p| p.pending.active.as_ref()),
        Some(ActivePending::DraftedAaDeckInsert)
    ) {
        return Err(ApplyError::InternalError(
            "ResolveDraftedAaInsert: no active DraftedAaDeckInsert pending".into(),
        ));
    }
    let drafted_len = state.players[player_idx].drafted_aa_cards.len();
    if selection_index >= drafted_len {
        return Err(ApplyError::InternalError(format!(
            "ResolveDraftedAaInsert: selection_index {selection_index} out of range (len {drafted_len})"
        )));
    }

    let chosen = state.players[player_idx]
        .drafted_aa_cards
        .remove(selection_index);
    state.players[player_idx].deck.push(chosen);
    state.players[player_idx].pending.active = None;
    crate::end_turn::finish_player_round_draw_and_maintenance(state, player_idx);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}
