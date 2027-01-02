//! DiscardForBonus card-local effect, resolution, and legal-action workflow.

use super::conditions::is_resolvable;
use super::utils::scale_effect;
use super::{QueuedEffect, ResolveChoiceError, ResolveResult};
use crate::legal_actions::cards::{is_pending_option_dominated, CombatPlayabilityContext};
use crate::undo::UndoStack;
use mk_data::cards::CARD_WOUND;
use mk_types::effect::CardEffect;
use mk_types::enums::DiscardForBonusFilter;
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, PendingDiscardForBonus};
use mk_types::state::{GameState, PlayerFlags};

pub(super) fn apply_discard_for_bonus(
    state: &mut GameState,
    player_idx: usize,
    choice_options: &[CardEffect],
    bonus_per_card: u32,
    max_discards: u32,
    discard_filter: DiscardForBonusFilter,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    // Filter to resolvable options only
    let resolvable: Vec<CardEffect> = choice_options
        .iter()
        .filter(|opt| is_resolvable(state, player_idx, opt))
        .cloned()
        .collect();

    if resolvable.is_empty() {
        return ResolveResult::Skipped;
    }

    // Prefer the queued source; older callers may only have a card in play.
    let source_card_id = source_card_id
        .cloned()
        .or_else(|| state.players[player_idx].play_area.last().cloned())
        .unwrap_or_else(|| CardId::from(super::UNKNOWN_SOURCE_CARD_ID));

    // Set ActivePending::DiscardForBonus directly
    let pending = PendingDiscardForBonus {
        source_card_id,
        choice_options: resolvable,
        bonus_per_card,
        max_discards,
        discard_filter,
    };
    state.players[player_idx].pending.active = Some(ActivePending::DiscardForBonus(pending));

    // Return PendingSet to pause the queue
    ResolveResult::PendingSet
}

/// Resolve a pending discard-for-bonus by picking a base effect and discard count.
///
/// Validates `choice_index` and `discard_count` against the eligible cards in hand
/// and `max_discards`, discards eligible cards, scales the chosen base effect by
/// `bonus_per_card * actual_discarded`, and drains the result through the effect queue.
pub(crate) fn resolve_discard_for_bonus_with_undo(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    discard_count: usize,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    // Extract the pending
    let pending = state.players[player_idx]
        .pending
        .active
        .take()
        .ok_or(ResolveChoiceError::NoPendingChoice)?;

    let dfb = match pending {
        ActivePending::DiscardForBonus(d) => d,
        other => {
            state.players[player_idx].pending.active = Some(other);
            return Err(ResolveChoiceError::NoPendingChoice);
        }
    };

    let actual_max = max_discard_count(&state.players[player_idx].hand, &dfb);
    if choice_index >= dfb.choice_options.len() || discard_count > actual_max {
        state.players[player_idx].pending.active = Some(ActivePending::DiscardForBonus(dfb));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    let chosen_base = dfb.choice_options[choice_index].clone();
    let movement_bonus_applied =
        std::mem::take(&mut state.players[player_idx].pending.movement_bonus_applied);

    // Discard eligible cards from hand and derive bonus from actual discards.
    let actual_discarded =
        discard_eligible_cards(state, player_idx, discard_count, dfb.discard_filter);
    debug_assert_eq!(actual_discarded, discard_count);
    let bonus = dfb
        .bonus_per_card
        .saturating_mul(u32::try_from(actual_discarded).unwrap_or(u32::MAX));

    // Scale the chosen effect by the bonus
    let final_effect = if bonus > 0 {
        scale_effect(&chosen_base, bonus)
    } else {
        chosen_base
    };

    // Drain through the effect queue
    let source_card_id = Some(dfb.source_card_id);
    super::continuation::run_effect(
        state,
        player_idx,
        QueuedEffect {
            effect: final_effect,
            source_card_id: source_card_id.clone(),
        },
        Vec::new(),
        super::continuation::PendingChoiceAttribution::optional_card(source_card_id)
            .with_movement_bonus_applied(movement_bonus_applied),
        undo,
    );
    Ok(())
}

pub(crate) fn enumerate_discard_for_bonus_choices(
    dfb: &PendingDiscardForBonus,
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    // Count eligible cards for discard
    let player = &state.players[player_idx];
    let is_interacting = player.flags.contains(PlayerFlags::IS_INTERACTING);
    let combat_ctx = crate::pvp::combat_phase_for_state(state)
        .map(|phase| CombatPlayabilityContext::from_state(state, player_idx, phase));
    let actual_max = max_discard_count(&player.hand, dfb);
    let pre_filter_len = actions.len();

    let allow_inf_explore =
        crate::faction_scenarios::can_use_influence_for_explore(state, player_idx)
            || crate::commerce::has_active_learning_discount(state, player_idx);
    // Enumerate: for each resolvable choice option × each discard count (0..=actual_max)
    for (ci, opt) in dfb.choice_options.iter().enumerate() {
        if !is_resolvable(state, player_idx, opt) {
            continue;
        }
        if is_pending_option_dominated(opt, is_interacting, allow_inf_explore, combat_ctx.as_ref())
        {
            continue;
        }
        for dc in 0..=actual_max {
            actions.push(LegalAction::ResolveDiscardForBonus {
                choice_index: ci,
                discard_count: dc,
            });
        }
    }

    // Safety: if ALL options were filtered, emit them all (don't deadlock).
    if !actions[pre_filter_len..]
        .iter()
        .any(|a| matches!(a, LegalAction::ResolveDiscardForBonus { .. }))
    {
        for (ci, opt) in dfb.choice_options.iter().enumerate() {
            if !is_resolvable(state, player_idx, opt) {
                continue;
            }
            for dc in 0..=actual_max {
                actions.push(LegalAction::ResolveDiscardForBonus {
                    choice_index: ci,
                    discard_count: dc,
                });
            }
        }
    }
}

fn discard_eligible_cards(
    state: &mut GameState,
    player_idx: usize,
    discard_count: usize,
    filter: DiscardForBonusFilter,
) -> usize {
    let player = &mut state.players[player_idx];
    let initial_hand_size = player.hand.len();
    let mut remaining = discard_count;

    match filter {
        DiscardForBonusFilter::WoundOnly => {
            // Discard wounds only
            let mut i = 0;
            while i < player.hand.len() && remaining > 0 {
                if player.hand[i].as_str() == CARD_WOUND {
                    let discarded = player.hand.remove(i);
                    player.discard.push(discarded);
                    remaining -= 1;
                } else {
                    i += 1;
                }
            }
        }
        DiscardForBonusFilter::AnyMaxOneWound => {
            // Discard any cards (up to 1 wound). Prefer non-wounds first.
            // First pass: discard non-wound cards
            let mut i = 0;
            while i < player.hand.len() && remaining > 0 {
                if player.hand[i].as_str() != CARD_WOUND {
                    let discarded = player.hand.remove(i);
                    player.discard.push(discarded);
                    remaining -= 1;
                } else {
                    i += 1;
                }
            }
            // Second pass: discard one wound if still needed
            if remaining > 0 {
                if let Some(wound_idx) = player
                    .hand
                    .iter()
                    .position(|c| c.as_str() == CARD_WOUND)
                {
                    let discarded = player.hand.remove(wound_idx);
                    player.discard.push(discarded);
                }
            }
        }
    }

    let discarded_count = initial_hand_size - player.hand.len();
    if discarded_count > 0 {
        player
            .flags
            .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
    }
    discarded_count
}

fn max_discard_count(hand: &[CardId], dfb: &PendingDiscardForBonus) -> usize {
    let eligible_count = count_eligible_for_discard(hand, dfb.discard_filter);
    usize::try_from(dfb.max_discards)
        .unwrap_or(usize::MAX)
        .min(eligible_count)
}

fn count_eligible_for_discard(hand: &[CardId], filter: DiscardForBonusFilter) -> usize {
    let wounds = hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
    match filter {
        DiscardForBonusFilter::WoundOnly => wounds,
        DiscardForBonusFilter::AnyMaxOneWound => (hand.len() - wounds) + wounds.min(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action_pipeline::apply_legal_action;
    use crate::legal_actions::enumerate_legal_actions_with_undo;
    use crate::setup::create_solo_game;
    use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_STOUT_RESOLVE};
    use mk_types::enums::{BasicManaColor, Hero, ManaColor, RoundPhase};
    use mk_types::state::{ManaToken, ManaTokenSource};

    fn setup_state_with_pending(
        hand: &[&str],
        bonus_per_card: u32,
        max_discards: u32,
        discard_filter: DiscardForBonusFilter,
    ) -> (GameState, PendingDiscardForBonus) {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = hand.iter().copied().map(CardId::from).collect();
        let pending = PendingDiscardForBonus {
            source_card_id: CardId::from(CARD_STOUT_RESOLVE),
            choice_options: vec![CardEffect::GainMove { amount: 3 }],
            bonus_per_card,
            max_discards,
            discard_filter,
        };
        state.players[0].pending.active = Some(ActivePending::DiscardForBonus(pending.clone()));
        (state, pending)
    }

    fn enumerated_discard_counts(pending: &PendingDiscardForBonus, state: &GameState) -> Vec<usize> {
        let mut actions = Vec::new();
        enumerate_discard_for_bonus_choices(pending, state, 0, &mut actions);
        actions
            .into_iter()
            .map(|action| match action {
                LegalAction::ResolveDiscardForBonus {
                    choice_index: 0,
                    discard_count,
                } => discard_count,
                other => panic!("unexpected action: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn any_max_one_wound_zero_non_wounds_two_wounds() {
        let (mut state, pending) = setup_state_with_pending(
            &[CARD_WOUND, CARD_WOUND],
            2,
            u32::MAX,
            DiscardForBonusFilter::AnyMaxOneWound,
        );

        assert_eq!(
            count_eligible_for_discard(&state.players[0].hand, DiscardForBonusFilter::AnyMaxOneWound),
            1
        );
        assert_eq!(enumerated_discard_counts(&pending, &state), vec![0, 1]);

        let before = serde_json::to_value(&state).unwrap();
        assert_eq!(
            resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 2, None),
            Err(ResolveChoiceError::InvalidChoiceIndex)
        );
        assert_eq!(serde_json::to_value(&state).unwrap(), before);

        resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 1, None).unwrap();
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 5);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
        assert_eq!(state.players[0].discard, vec![CardId::from(CARD_WOUND)]);
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
    }

    #[test]
    fn any_max_one_wound_one_non_wound_three_wounds() {
        let (mut state, pending) = setup_state_with_pending(
            &[CARD_MARCH, CARD_WOUND, CARD_WOUND, CARD_WOUND],
            2,
            u32::MAX,
            DiscardForBonusFilter::AnyMaxOneWound,
        );

        assert_eq!(
            count_eligible_for_discard(&state.players[0].hand, DiscardForBonusFilter::AnyMaxOneWound),
            2
        );
        assert_eq!(enumerated_discard_counts(&pending, &state), vec![0, 1, 2]);

        let before = serde_json::to_value(&state).unwrap();
        assert_eq!(
            resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 3, None),
            Err(ResolveChoiceError::InvalidChoiceIndex)
        );
        assert_eq!(serde_json::to_value(&state).unwrap(), before);

        resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 2, None).unwrap();
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 7);
        assert_eq!(
            state.players[0].hand,
            vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)]
        );
        assert_eq!(
            state.players[0].discard,
            vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)]
        );
    }

    #[test]
    fn any_max_one_wound_two_non_wounds_one_wound() {
        let (mut state, pending) = setup_state_with_pending(
            &[CARD_MARCH, CARD_RAGE, CARD_WOUND],
            2,
            u32::MAX,
            DiscardForBonusFilter::AnyMaxOneWound,
        );

        assert_eq!(
            count_eligible_for_discard(&state.players[0].hand, DiscardForBonusFilter::AnyMaxOneWound),
            3
        );
        assert_eq!(
            enumerated_discard_counts(&pending, &state),
            vec![0, 1, 2, 3]
        );

        resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 3, None).unwrap();
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 9);
        assert!(state.players[0].hand.is_empty());
        assert_eq!(
            state.players[0].discard,
            vec![
                CardId::from(CARD_MARCH),
                CardId::from(CARD_RAGE),
                CardId::from(CARD_WOUND),
            ]
        );
    }

    #[test]
    fn any_max_one_wound_respects_max_discards_smaller_than_eligible() {
        let (mut state, pending) = setup_state_with_pending(
            &[CARD_MARCH, CARD_RAGE, CARD_WOUND],
            2,
            2,
            DiscardForBonusFilter::AnyMaxOneWound,
        );

        assert_eq!(
            count_eligible_for_discard(&state.players[0].hand, DiscardForBonusFilter::AnyMaxOneWound),
            3
        );
        assert_eq!(enumerated_discard_counts(&pending, &state), vec![0, 1, 2]);

        let before = serde_json::to_value(&state).unwrap();
        assert_eq!(
            resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 3, None),
            Err(ResolveChoiceError::InvalidChoiceIndex)
        );
        assert_eq!(serde_json::to_value(&state).unwrap(), before);

        resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 2, None).unwrap();
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 7);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
        assert_eq!(
            state.players[0].discard,
            vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)]
        );
    }

    #[test]
    fn wound_only_rejects_discard_count_exceeding_wounds_or_max_discards() {
        let (mut no_wound_state, no_wound_pending) = setup_state_with_pending(
            &[CARD_MARCH],
            1,
            1,
            DiscardForBonusFilter::WoundOnly,
        );
        assert_eq!(
            enumerated_discard_counts(&no_wound_pending, &no_wound_state),
            vec![0]
        );
        let before = serde_json::to_value(&no_wound_state).unwrap();
        assert_eq!(
            resolve_discard_for_bonus_with_undo(&mut no_wound_state, 0, 0, 1, None),
            Err(ResolveChoiceError::InvalidChoiceIndex)
        );
        assert_eq!(serde_json::to_value(&no_wound_state).unwrap(), before);

        let (mut capped_state, capped_pending) = setup_state_with_pending(
            &[CARD_WOUND, CARD_WOUND],
            1,
            1,
            DiscardForBonusFilter::WoundOnly,
        );
        assert_eq!(
            enumerated_discard_counts(&capped_pending, &capped_state),
            vec![0, 1]
        );
        let before_capped = serde_json::to_value(&capped_state).unwrap();
        assert_eq!(
            resolve_discard_for_bonus_with_undo(&mut capped_state, 0, 0, 2, None),
            Err(ResolveChoiceError::InvalidChoiceIndex)
        );
        assert_eq!(serde_json::to_value(&capped_state).unwrap(), before_capped);
    }

    #[test]
    fn powered_stout_resolve_end_to_end_with_multiple_wounds() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].hand = vec![
            CardId::from(CARD_STOUT_RESOLVE),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let play_action = legal
            .actions
            .iter()
            .find(|action| {
                matches!(
                    action,
                    LegalAction::PlayCardPowered {
                        hand_index: 0,
                        card_id,
                        mana_color: Some(BasicManaColor::Green),
                    } if card_id.as_str() == CARD_STOUT_RESOLVE
                )
            })
            .cloned()
            .expect("Powered Stout Resolve should be legal");
        apply_legal_action(&mut state, &mut undo, 0, &play_action, legal.epoch).unwrap();

        let pending_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let dfb_actions: Vec<(usize, usize)> = pending_legal
            .actions
            .iter()
            .filter_map(|action| match action {
                LegalAction::ResolveDiscardForBonus {
                    choice_index,
                    discard_count,
                } => Some((*choice_index, *discard_count)),
                _ => None,
            })
            .collect();
        assert_eq!(dfb_actions, vec![(0, 0), (0, 1), (0, 2)]);

        // Direct pipeline rejection of overcounted discard_count leaves state & undo untouched.
        let before = serde_json::to_value(&state).unwrap();
        let before_undo_depth = undo.depth();
        let before_undo_checkpoint = undo.is_checkpoint_active();
        assert!(apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 3,
            },
            pending_legal.epoch,
        )
        .is_err());
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
        assert_eq!(undo.depth(), before_undo_depth);
        assert_eq!(undo.is_checkpoint_active(), before_undo_checkpoint);

        // Resolving max valid count (2) discards 1 non-wound + 1 wound and grants 3 + 2*2 = 7 move.
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 2,
            },
            pending_legal.epoch,
        )
        .unwrap();
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 7);
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
        assert_eq!(
            state.players[0].discard,
            vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)]
        );

        // Undo restores the pre-resolution DiscardForBonus pending state cleanly.
        let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(post_legal.actions.contains(&LegalAction::Undo));
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, post_legal.epoch)
            .unwrap();
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::DiscardForBonus(_))
        ));
        assert_eq!(state.players[0].move_points, 0);
        assert_eq!(state.players[0].hand.len(), 3);
        assert!(state.players[0].discard.is_empty());
    }
}
