//! Card mana costs and complete payments, shared by enumeration and execution.

use mk_data::cards::{CardDefinition, PoweredBy};
use mk_types::effect::CardEffect;
use mk_types::legal_action::ManaSourceInfo;
use mk_types::enums::{BasicManaColor, DeedCardType, ManaColor, ManaSourceType};
use mk_types::pending::{CardManaPayment, CardManaSource, EffectMode};
use mk_types::state::{GameState, PlayerState};

use crate::mana;

use crate::card_play::{consume_specific_mana_source_with, to_basic_mana_color};

#[derive(Clone, Copy)]
pub(crate) enum CardManaCost {
    Free,
    Color(BasicManaColor),
    ColorAndBlack(BasicManaColor),
}

/// Return a card's basic or powered effect for `mode`.
pub(crate) fn card_mode_effect(card: &CardDefinition, mode: EffectMode) -> &CardEffect {
    match mode {
        EffectMode::Basic => &card.basic_effect,
        EffectMode::Powered => &card.powered_effect,
    }
}

pub(crate) fn cost(
    card: &CardDefinition,
    mode: EffectMode,
    selected_color: Option<BasicManaColor>,
) -> Option<CardManaCost> {
    use CardManaCost::{Color, ColorAndBlack, Free};

    match (card.card_type, mode, card.powered_by) {
        (DeedCardType::Spell, EffectMode::Basic, PoweredBy::Single(color)) => Some(Color(color)),
        (DeedCardType::Spell, EffectMode::Powered, PoweredBy::Single(color))
            if selected_color.is_none_or(|selected| selected == color) =>
        {
            Some(ColorAndBlack(color))
        }
        (DeedCardType::Spell, _, _) => None,
        (_, EffectMode::Basic, _) | (_, EffectMode::Powered, PoweredBy::Free) => Some(Free),
        (_, EffectMode::Powered, PoweredBy::Single(color))
            if selected_color.is_none_or(|selected| selected == color) =>
        {
            Some(Color(color))
        }
        (_, EffectMode::Powered, PoweredBy::Either(c1, c2)) => {
            selected_color.filter(|&c| c == c1 || c == c2).map(Color)
        }
        (_, EffectMode::Powered, PoweredBy::AnyBasic) => selected_color.map(Color),
        _ => None,
    }
}

pub(crate) fn can_pay(
    state: &GameState,
    player_idx: usize,
    card: &CardDefinition,
    mode: EffectMode,
    color: Option<BasicManaColor>,
) -> bool {
    can_pay_from_hand(state, player_idx, card, mode, color, None)
}

pub(crate) fn can_pay_from_hand(
    state: &GameState,
    player_idx: usize,
    card: &CardDefinition,
    mode: EffectMode,
    color: Option<BasicManaColor>,
    source_hand_index: Option<usize>,
) -> bool {
    match cost(card, mode, color) {
        Some(CardManaCost::Free) => true,
        Some(cost) => payments_for_card_from_hand(
            state,
            player_idx,
            card,
            mode,
            cost,
            source_hand_index,
        )
        .next()
        .is_some(),
        None => false,
    }
}

/// Complete payments for `card` in `mode`, filtering out payments that would
/// leave mandatory post-payment resources unpayable (e.g., Magic Talent powered,
/// Mana Bolt, Sacrifice, Mana Radiance, Mana Claim, Mind Read) or, for `CardBoost`,
/// leave no playable boost target.
pub(crate) fn payments_for_card<'a>(
    state: &'a GameState,
    player_idx: usize,
    card: &CardDefinition,
    mode: EffectMode,
    cost: CardManaCost,
) -> impl Iterator<Item = CardManaPayment> + 'a {
    payments_for_card_from_hand(state, player_idx, card, mode, cost, None)
}

/// Complete payments for `card` in `mode`, filtering out payments that would
/// leave mandatory post-payment resources unpayable (e.g., Magic Talent powered,
/// Mana Bolt, Sacrifice, Mana Radiance, Mana Claim, Mind Read) or, for `CardBoost`,
/// leave no playable boost target.
///
/// While the player holds an `Immediate` mana token, restricts to payments that
/// either directly consume the `Immediate` token (leaving post-payment resources
/// satisfied) or leave it consumable by a mandatory post-payment mana consumer.
pub(crate) fn payments_for_card_from_hand<'a>(
    state: &'a GameState,
    player_idx: usize,
    card: &CardDefinition,
    mode: EffectMode,
    cost: CardManaCost,
    source_hand_index: Option<usize>,
) -> impl Iterator<Item = CardManaPayment> + 'a {
    let effect = card_mode_effect(card, mode);
    let resource_check = crate::effect_queue::post_payment_resource_check(effect);
    let filter_card_boost = matches!(effect, CardEffect::CardBoost { .. })
        && crate::legal_actions::cards::has_any_action_card_boost_target(
            state,
            player_idx,
            source_hand_index,
        );
    let requires_immediate = state.players[player_idx].has_immediate_spend_mana();
    let strong_spell = matches!(cost, CardManaCost::ColorAndBlack(_));
    payments(state, player_idx, cost).filter(move |payment| {
        if requires_immediate {
            let direct_immediate =
                payment_uses_immediate_mana(state, player_idx, strong_spell, payment);
            if !direct_immediate {
                return !filter_card_boost
                    && resource_check.can_consume_immediate_mana_after_payment(
                        state,
                        player_idx,
                        payment,
                    );
            }
        }
        if filter_card_boost {
            crate::legal_actions::cards::has_playable_card_boost_target_for_payment(
                state,
                player_idx,
                source_hand_index,
                Some(payment),
            )
        } else {
            resource_check.is_satisfied_after_payment(state, player_idx, payment, source_hand_index)
        }
    })
}

/// Whether `payment` directly consumes a `ManaTokenSource::Immediate` token.
pub(crate) fn payment_uses_immediate_mana(
    state: &GameState,
    player_idx: usize,
    strong_spell: bool,
    payment: &CardManaPayment,
) -> bool {
    let player = &state.players[player_idx];
    payment.sources().into_iter().any(|source| match source {
        CardManaSource::Spend(info) if info.source_type == ManaSourceType::Token => {
            player.pure_mana.iter().any(|token| {
                token.is_immediate_spend()
                    && token.color == info.color
                    && (!strong_spell || !token.cannot_power_spells)
            })
        }
        _ => false,
    })
}

pub(crate) fn payments(
    state: &GameState,
    player_idx: usize,
    cost: CardManaCost,
) -> impl Iterator<Item = CardManaPayment> + '_ {
    let (color, strong_spell) = match cost {
        CardManaCost::Free => (None, false),
        CardManaCost::Color(color) => (Some(color), false),
        CardManaCost::ColorAndBlack(color) => (Some(color), true),
    };
    let budget = mana::source_dice_budget(state, player_idx);
    color.into_iter().flat_map(move |color| {
        sources(state, player_idx, color.into(), strong_spell, budget).flat_map(move |colored| {
            let single = (!strong_spell).then(|| CardManaPayment::Single(colored.clone()));
            let pairs = strong_spell
                .then(|| sources(state, player_idx, ManaColor::Black, true, budget))
                .into_iter()
                .flatten()
                .filter_map(move |black| {
                    let player = &state.players[player_idx];
                    let after_colored = spend_card_source(player, budget, &colored)?;
                    spend_card_source(player, after_colored, &black)?;
                    (!same_die(&colored, &black)).then(|| CardManaPayment::WithBlack {
                        colored: colored.clone(),
                        black,
                    })
                });
            single.into_iter().chain(pairs)
        })
    })
}

pub(crate) fn spend(
    state: &mut GameState,
    player_idx: usize,
    payment: &CardManaPayment,
    target_color: Option<BasicManaColor>,
    undo: Option<&mut crate::undo::UndoStack>,
) {
    let strong_spell = matches!(payment, CardManaPayment::WithBlack { .. });
    let mut effective_colors = Vec::with_capacity(2);
    for (slot_idx, source) in payment.sources().enumerate() {
        let spent_color = match source {
            CardManaSource::Spend(info) => consume_specific_mana_source_with(state, player_idx, info, |token| {
                !strong_spell || !token.cannot_power_spells
            }),
            CardManaSource::Endless { endless } => *endless,
        };
        // Only slot 0 (`colored_source()`) substitutes for `target_color`;
        // `CardManaPayment::WithBlack` slot 1 is untyped Black.
        let effective = match spent_color {
            ManaColor::Gold | ManaColor::Black if slot_idx == 0 => target_color,
            other => other.to_basic(),
        };
        if let Some(basic) = effective {
            effective_colors.push(basic);
        }
    }
    let spent_count = 1 + u32::from(strong_spell);
    crate::pvp::record_pvp_attack_mana_spent(state, player_idx, spent_count);
    mana::check_mana_curse_trigger(state, player_idx, &effective_colors, undo);
}

/// Revalidate a saved payment before spending either source.
pub(crate) fn payment_is_available(
    state: &GameState,
    player_idx: usize,
    card: &CardDefinition,
    mode: EffectMode,
    payment: &CardManaPayment,
) -> bool {
    let matches_cost = |selected_color| {
        cost(card, mode, selected_color).is_some_and(|cost| {
            payments_for_card(state, player_idx, card, mode, cost).any(|option| option == *payment)
        })
    };
    if mode == EffectMode::Powered && card.card_type != DeedCardType::Spell {
        let paid_color = to_basic_mana_color(payment.colored_source().color());
        if matches!(card.powered_by, PoweredBy::AnyBasic | PoweredBy::Either(..))
            && paid_color.is_none()
        {
            return card
                .powered_by
                .allowed_colors()
                .any(|color| matches_cost(Some(color)));
        }
        return matches_cost(paid_color);
    }
    matches_cost(None)
}

fn sources(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
    strong_spell: bool,
    budget: mana::SourceDiceBudget,
) -> impl Iterator<Item = CardManaSource> + '_ {
    let player = &state.players[player_idx];
    let gold_available = mana::is_gold_mana_allowed(state, player_idx);
    let black_available = mana::is_black_mana_allowed(state, player_idx);
    let can_use_color = color != ManaColor::Black || black_available;
    let is_matching = move |source_color| {
        can_use_color
            && (source_color == color
                || (color != ManaColor::Black && source_color == ManaColor::Gold && gold_available))
    };
    let has_token = |token_color| {
        is_matching(token_color)
            && player.pure_mana.iter().any(|token| {
                token.color == token_color && (!strong_spell || !token.cannot_power_spells)
            })
    };
    let from_personal_supply = |source_type, color| {
        CardManaSource::Spend(ManaSourceInfo {
            source_type,
            color,
            die_id: None,
        })
    };

    let endless = can_use_color && mana::has_endless_mana(state, player_idx, color);
    let personal = [
        endless.then_some(CardManaSource::Endless { endless: color }),
        has_token(color).then(|| from_personal_supply(ManaSourceType::Token, color)),
        has_token(ManaColor::Gold).then(|| from_personal_supply(ManaSourceType::Token, ManaColor::Gold)),
        to_basic_mana_color(color)
            .filter(|color| match color {
                BasicManaColor::Red => player.crystals.red,
                BasicManaColor::Blue => player.crystals.blue,
                BasicManaColor::Green => player.crystals.green,
                BasicManaColor::White => player.crystals.white,
            } > 0)
            .map(|_| from_personal_supply(ManaSourceType::Crystal, color)),
    ];
    let dice = mana::spendable_source_dice(state, player_idx, budget)
        .filter(move |die| {
            mana::is_die_usable_for_color(die, state, player_idx, color)
                && !(die.color == ManaColor::Gold
                    && mana::is_gold_die_blocked_for_color(state, color, &[]))
        })
        .map(|die| {
            CardManaSource::Spend(ManaSourceInfo {
                source_type: ManaSourceType::Die,
                color: die.color,
                die_id: Some(die.id.as_str().to_owned()),
            })
        });
    personal.into_iter().flatten().chain(dice)
}

fn spend_card_source(
    player: &PlayerState,
    budget: mana::SourceDiceBudget,
    source: &CardManaSource,
) -> Option<mana::SourceDiceBudget> {
    match source {
        CardManaSource::Spend(source)
            if source.source_type == ManaSourceType::Die
                && source
                    .die_id
                    .as_deref()
                    .is_some_and(|id| !mana::is_stored_mana_steal(player, id)) =>
        {
            budget.spend(source.color)
        }
        _ => Some(budget),
    }
}

fn same_die(first: &CardManaSource, second: &CardManaSource) -> bool {
    matches!((first, second), (CardManaSource::Spend(first), CardManaSource::Spend(second))
        if first.die_id.is_some() && first.die_id == second.die_id)
}
