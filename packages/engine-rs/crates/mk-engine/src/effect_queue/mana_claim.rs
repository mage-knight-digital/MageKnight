//! Mana Claim's die selection, burst/sustained mode choice, and resolvability workflow.
//! Legacy choice ordering, continuations, and pending shape are preserved.

use super::utils::{
    available_basic_source_dice, resolve_eligible_noop_choice, resume_continuation,
};
use super::{ResolveChoiceError, ResolveResult};
use crate::undo::UndoStack;
use mk_data::cards::CARD_MANA_CLAIM;
use mk_types::effect::CardEffect;
use mk_types::enums::{BasicManaColor, ManaColor};
use mk_types::ids::{CardId, SourceDieId};
use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};
use mk_types::pending::{
    ActivePending, CardManaPayment, ChoiceResolution, ContinuationEntry, PendingChoice,
};
use mk_types::state::{GameState, ManaToken, ManaTokenSource, SourceDie};

fn is_claimable_die(state: &GameState, die: &SourceDie) -> bool {
    crate::mana::is_in_source(state, die) && !die.is_depleted && die.color.is_basic()
}

pub(super) fn is_resolvable(state: &GameState) -> bool {
    state.source.dice.iter().any(|die| is_claimable_die(state, die))
}

pub(super) fn is_resolvable_after_payment(state: &GameState, payment: &CardManaPayment) -> bool {
    state.source.dice.iter().any(|die| {
        is_claimable_die(state, die)
            && !super::conditions::payment_spends_die(payment, die.id.as_str())
    })
}

/// Mana Claim: select an unclaimed basic-color die from the source.
pub(super) fn apply_mana_claim(
    state: &mut GameState,
    player_idx: usize,
    with_curse: bool,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    let source_card_id = source_card_id
        .cloned()
        .or_else(|| state.players[player_idx].play_area.last().cloned());
    resolve_eligible_noop_choice(
        available_basic_source_dice(state),
        |(die_id, color)| {
            // Auto-select die → go to mode choice
            setup_mana_claim_mode_choice(
                state,
                player_idx,
                die_id,
                color,
                with_curse,
                source_card_id,
                Vec::new(),
            );
            ResolveResult::PendingSet
        },
        |eligible_dice| {
            let (die_ids, die_colors) = eligible_dice.into_iter().unzip();
            ChoiceResolution::ManaClaimDieSelect {
                with_curse,
                die_ids,
                die_colors,
            }
        },
    )
}

/// Resume a saved Mana Claim die or mode selection.
pub(super) fn resolve_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let source_card_id = choice.card_id.clone();
    match &choice.resolution {
        ChoiceResolution::ManaClaimDieSelect {
            with_curse,
            die_ids,
            die_colors,
        } => {
            if choice_index < die_ids.len() {
                let die_id = die_ids[choice_index].clone();
                let color = die_colors[choice_index];
                // Set up step 2: burst vs sustained
                setup_mana_claim_mode_choice(
                    state,
                    player_idx,
                    die_id,
                    color,
                    *with_curse,
                    source_card_id,
                    choice.continuation,
                );
            } else {
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
            }
            Ok(())
        }
        ChoiceResolution::ManaClaimModeSelect {
            die_id,
            color,
            with_curse,
        } => {
            let did = die_id.clone();
            let col = *color;
            let curse = *with_curse;
            if !execute_mana_claim_mode(state, player_idx, &did, col, curse, choice_index) {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Mana Claim die is no longer available".into(),
                ));
            }
            // Preserve each continuation entry's own source attribution (#1283).
            resume_continuation(state, player_idx, None, choice.continuation, undo);
            Ok(())
        }
        _ => Err(ResolveChoiceError::InternalError(
            "unexpected Mana Claim choice".to_string(),
        )),
    }
}

/// Set up the Mana Claim mode choice (burst vs sustained) as a pending choice.
fn setup_mana_claim_mode_choice(
    state: &mut GameState,
    player_idx: usize,
    die_id: SourceDieId,
    color: BasicManaColor,
    with_curse: bool,
    source_card_id: Option<CardId>,
    continuation: Vec<ContinuationEntry>,
) {
    // Option 0: Burst (3 tokens)
    // Option 1: Sustained (1 token/turn)
    let options = vec![CardEffect::Noop, CardEffect::Noop];
    state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: source_card_id,
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation,
        movement_bonus_applied: false,
        resolution: ChoiceResolution::ManaClaimModeSelect {
            die_id,
            color,
            with_curse,
        },
    }));
}

/// Execute Mana Claim mode choice.
/// Index 0 = Burst (3 tokens), Index 1 = Sustained (1 token/turn modifier).
fn execute_mana_claim_mode(
    state: &mut GameState,
    player_idx: usize,
    die_id: &SourceDieId,
    color: BasicManaColor,
    with_curse: bool,
    choice_index: usize,
) -> bool {
    let player_id = state.players[player_idx].id.clone();

    let Some(index) = state.source.dice.iter().position(|die| {
        die.id == *die_id
            && die.color == ManaColor::from(color)
            && !die.is_depleted
            && crate::mana::is_in_source(state, die)
    }) else {
        return false;
    };
    state.source.dice[index].taken_by_player_id = Some(player_id.clone());

    match choice_index {
        0 => {
            // Burst: gain 3 mana tokens of the die's color
            let mana_color = ManaColor::from(color);
            let player = &mut state.players[player_idx];
            for _ in 0..3 {
                player.pure_mana.push(ManaToken {
                    color: mana_color,
                    source: ManaTokenSource::Die,
                    cannot_power_spells: false,
                });
            }
        }
        1 => {
            // Sustained: add modifier that grants 1 token per turn
            crate::modifiers::push_modifier(
                state,
                player_idx,
                "mana_claim_sustained",
                ModifierSource::Card {
                    card_id: CardId::from(CARD_MANA_CLAIM),
                    player_id,
                },
                ModifierDuration::Round,
                ModifierScope::SelfScope,
                ModifierEffect::ManaClaimSustained {
                    color,
                    claimed_die_id: die_id.clone(),
                },
            );

            // Also grant 1 immediate token (sustained starts producing this turn)
            let mana_color = ManaColor::from(color);
            state.players[player_idx].pure_mana.push(ManaToken {
                color: mana_color,
                source: ManaTokenSource::Die,
                cannot_power_spells: false,
            });
        }
        _ => {} // Invalid index, ignore
    }

    // with_curse: In solo mode, the curse part is a no-op (no other players).
    // In multiplayer it would apply ManaCurse modifiers to other players.
    let _ = with_curse;
    true
}
