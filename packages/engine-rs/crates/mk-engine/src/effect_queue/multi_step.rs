//! Multi-step and cost-based effect handlers.

use mk_data::cards::{CARD_MAXIMAL_EFFECT, CARD_WOUND};
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::{CardId, SourceDieId};
use mk_types::pending::{
    ActivePending, AttackDefeatFameTracker, ChoiceResolution, DeferredPending,
    PendingMaximalEffect, EffectMode,
};
use mk_types::state::*;

use super::{QueuedEffect, ResolveResult};
use super::atomic::apply_gain_attack_with_outcome;
use super::conditions::is_resolvable;
use super::utils::*;

/// Apply MaximalEffect — select a non-wound action card in hand, then play its
/// basic/powered effect multiplied.
/// Basic: multiplier 3. Powered: multiplier 2 (uses powered effect).
pub(super) fn apply_maximal_effect(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    let player = &state.players[player_idx];

    let has_eligible = !eligible_action_hand_indices(&player.hand).is_empty();

    if !has_eligible {
        return ResolveResult::Skipped;
    }

    let source_card_id = source_card_id
        .cloned()
        .or_else(|| state.players[player_idx].play_area.last().cloned())
        .unwrap_or_else(|| CardId::from(CARD_MAXIMAL_EFFECT));

    let multiplier = match mode {
        EffectMode::Basic => 3,
        EffectMode::Powered => 2,
    };

    state.players[player_idx].pending.active =
        Some(ActivePending::MaximalEffect(PendingMaximalEffect {
            source_card_id,
            multiplier,
            effect_kind: mode,
        }));

    ResolveResult::PendingSet
}

/// Apply DiscardForAttack effect — discard or throw away an action card, then gain attack based on card color.
///
/// Finds eligible hand cards (BasicAction or AdvancedAction), presents as choice.
/// Each choice option is the attack effect for the card's color.
/// 0 eligible → skip. 1 eligible → auto-resolve. N → NeedsChoice.
pub(super) fn apply_discard_for_attack(
    state: &mut GameState,
    player_idx: usize,
    attacks_by_color: &[(BasicManaColor, CardEffect)],
    destination: HandCardDestination,
) -> ResolveResult {
    if !crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }

    let player = &state.players[player_idx];

    // Find eligible hand cards and their color-based attack effects
    let (eligible_indices, options) = hand_card_effect_choices(
        &player.hand,
        |card_id| is_eligible_discard_for_attack_card(card_id, attacks_by_color),
        |card_id| {
            let matching_effects: Vec<CardEffect> =
                mk_data::cards::action_card_colors(card_id.as_str())
                    .into_iter()
                    .filter_map(|color| {
                        attacks_by_color
                            .iter()
                            .find(|(attack_color, _)| *attack_color == color)
                            .map(|(_, effect)| effect.clone())
                    })
                    .collect();
            match matching_effects.len() {
                0 => CardEffect::Noop,
                1 => matching_effects.into_iter().next().expect("checked len == 1"),
                _ => CardEffect::Choice {
                    options: matching_effects,
                },
            }
        },
    );

    resolve_choice_options(
        eligible_indices,
        options,
        |hand_idx, attack_effect| {
            let player = &mut state.players[player_idx];
            move_hand_card_to_destination(player, hand_idx, destination);
            ResolveResult::Decomposed(vec![attack_effect])
        },
        |eligible_indices| ChoiceResolution::DiscardThenContinue {
            eligible_indices,
            destination,
        },
    )
}

/// Apply DiscardCardsForAttack effect (Sword of Justice / Bow of Starsdawn basic).
///
/// Opens a `SubsetSelection` over all non-Wound cards in hand (0..N selections).
/// When no non-Wound cards remain, skips cleanly so any trailing continuation runs immediately.
pub(super) fn apply_discard_cards_for_attack(
    state: &mut GameState,
    player_idx: usize,
    attack_per_card: u32,
    combat_type: CombatType,
    element: Element,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    if !crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }

    let eligible_hand_indices: Vec<usize> = state.players[player_idx]
        .hand
        .iter()
        .enumerate()
        .filter_map(|(idx, card_id)| (card_id.as_str() != CARD_WOUND).then_some(idx))
        .collect();

    if eligible_hand_indices.is_empty() {
        return ResolveResult::Skipped;
    }

    let pool_size = eligible_hand_indices.len();
    state.players[player_idx].pending.active = Some(ActivePending::SubsetSelection(
        mk_types::pending::SubsetSelectionState {
            kind: mk_types::pending::SubsetSelectionKind::DiscardCardsForAttack {
                eligible_hand_indices,
                attack_per_card,
                combat_type,
                element,
                source_card_id: source_card_id.cloned(),
            },
            pool_size,
            max_selections: pool_size,
            min_selections: 0,
            selected: Vec::new(),
        },
    ));

    ResolveResult::PendingSet
}

/// Basic colors Pure Magic grants an effect for right now (Blue/Red need Combat),
/// filtered to those `is_payable` accepts.
pub(super) fn pure_magic_payable_colors(
    state: &GameState,
    is_payable: impl Fn(ManaColor) -> bool,
) -> impl Iterator<Item = BasicManaColor> {
    let in_combat = crate::pvp::is_in_any_combat(state);
    ALL_BASIC_MANA_COLORS.into_iter().filter(move |&color| {
        pure_magic_effect_for_color(color, 0, in_combat).is_some()
            && is_payable(ManaColor::from(color))
    })
}

/// Apply Pure Magic effect — pay a basic-color mana, gain the effect for that color.
///
/// Green→Move, White→Influence, Blue→Block(combat), Red→Attack(combat).
/// Any token, crystal or usable Source die pays, and Gold stands in for a basic
/// color when allowed (Pure Magic S2, Mana A10/S4/S12). The source for the chosen
/// color is picked by the shared payment priority in `mana::select_mana_payment`.
pub(super) fn apply_pure_magic(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
) -> ResolveResult {
    let in_combat = crate::pvp::is_in_any_combat(state);
    let (paid_colors, options): (Vec<ManaColor>, Vec<CardEffect>) =
        pure_magic_payable_colors(state, |color| {
            crate::mana::can_afford_for_current_mode(state, player_idx, color)
        })
        .filter_map(|color| {
            pure_magic_effect_for_color(color, amount, in_combat)
                .map(|effect| (ManaColor::from(color), effect))
        })
        .unzip();

    resolve_choice_options(
        paid_colors,
        options,
        |color, effect| match crate::mana::consume_mana_cost(state, player_idx, color) {
            Some(consumed_color) => {
                ResolveResult::DecomposedWithManaSpent(vec![effect], consumed_color)
            }
            None => ResolveResult::Skipped,
        },
        |token_colors| ChoiceResolution::PureMagicConsume { token_colors },
    )
}

/// Get the effect for Pure Magic given a color.
/// Green→Move, White→Influence, Blue→Block(combat only), Red→Attack(combat only).
pub(super) fn pure_magic_effect_for_color(
    color: BasicManaColor,
    amount: u32,
    in_combat: bool,
) -> Option<CardEffect> {
    match color {
        BasicManaColor::Green => Some(CardEffect::GainMove { amount }),
        BasicManaColor::White => Some(CardEffect::GainInfluence { amount }),
        BasicManaColor::Blue => {
            if in_combat {
                Some(CardEffect::GainBlock {
                    amount,
                    element: Element::Physical,
                })
            } else {
                None
            }
        }
        BasicManaColor::Red => {
            if in_combat {
                Some(CardEffect::GainAttack {
                    amount,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                })
            } else {
                None
            }
        }
    }
}

// =============================================================================
// Multi-step / cost effect handlers
// =============================================================================

/// The token or Source die that pays Crystallize for `color`, Gold standing in when
/// allowed (Mana S5). Crystals are excluded: re-crystallizing one gains nothing.
/// Crystals are the last payment priority, so dropping a crystal pick is exact.
fn crystallize_payment(
    state: &GameState,
    player_idx: usize,
    color: BasicManaColor,
) -> Option<crate::mana::ManaPaymentSource> {
    if state.players[player_idx].has_immediate_spend_mana()
        && !crate::mana::can_pay_color_using_immediate_mana(state, player_idx, color.into())
    {
        return None;
    }
    crate::mana::select_mana_payment(state, player_idx, color.into())
        .filter(|source| !matches!(source, crate::mana::ManaPaymentSource::Crystal(_)))
}

/// Whether Crystallize can turn some mana into a crystal of a basic color.
pub(super) fn can_crystallize(state: &GameState, player_idx: usize) -> bool {
    ALL_BASIC_MANA_COLORS
        .into_iter()
        .any(|color| crystallize_payment(state, player_idx, color).is_some())
}

/// Pay Crystallize's mana for `color`, returning the actual color consumed.
pub(super) fn consume_crystallize_source(
    state: &mut GameState,
    player_idx: usize,
    color: BasicManaColor,
) -> Option<ManaColor> {
    let source = crystallize_payment(state, player_idx, color)?;
    crate::mana::consume_mana_payment_plan_for_costs(
        state,
        player_idx,
        &[source],
        &[ManaColor::from(color)],
    )
    .ok()?
    .into_iter()
    .next()
}

/// Convert one mana (token or usable Source die, Gold as any basic color when allowed)
/// to a crystal. If no sources, skip. If one color, auto-crystallize. If multiple, offer choice.
pub(super) fn apply_convert_mana_to_crystal(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let available_colors: Vec<BasicManaColor> = ALL_BASIC_MANA_COLORS
        .into_iter()
        .filter(|&color| crystallize_payment(state, player_idx, color).is_some())
        .collect();

    let options: Vec<CardEffect> = available_colors
        .iter()
        .map(|&color| CardEffect::GainCrystal { color: Some(color) })
        .collect();

    resolve_choice_options(
        available_colors,
        options,
        |color, _effect| {
            // Auto-crystallize the only color (prefer token over die).
            let Some(consumed_color) = consume_crystallize_source(state, player_idx, color) else {
                return ResolveResult::Skipped;
            };
            gain_crystal_color(state, player_idx, color);
            ResolveResult::AppliedWithManaSpent(consumed_color)
        },
        |_| ChoiceResolution::CrystallizeConsume,
    )
}

/// Move the chosen `CardBoost` target from hand to `play_area` and consume one
/// matching `ShapeshiftActive` charge if it transforms the card's powered effect.
/// Returns the moved card's ID, or `None` if `hand_idx` is out of bounds.
pub(super) fn move_boost_target_to_play_area(
    state: &mut GameState,
    player_idx: usize,
    hand_idx: usize,
) -> Option<CardId> {
    let card = {
        let player = &mut state.players[player_idx];
        if hand_idx >= player.hand.len() {
            return None;
        }
        let card = player.hand.remove(hand_idx);
        player.play_area.push(card.clone());
        player.flags.insert(PlayerFlags::CARD_BOOST_COMBO_ACTIVE);
        card
    };
    if let Some(def) = mk_data::cards::get_card(card.as_str()) {
        crate::skills::skills_complex::consume_shapeshift_charge(
            state,
            player_idx,
            card.as_str(),
            &def.powered_effect,
        );
    }
    Some(card)
}

/// Apply CardBoost — find eligible hand cards, present boosted powered effects.
///
/// Eligible cards: BasicAction or AdvancedAction (not wounds, spells, artifacts).
/// - 0 eligible → skip
/// - 1 eligible → auto-select (move to play_area, resolve boosted powered_effect)
/// - N eligible → NeedsChoice with BoostTarget resolution
pub(super) fn apply_card_boost(state: &mut GameState, player_idx: usize, bonus: u32) -> ResolveResult {
    let player = &state.players[player_idx];

    // Find eligible hand cards: BasicAction or AdvancedAction.
    // Exclude Magic Talent when no offer spell is currently affordable after
    // spending the booster's mana so boosting cannot select a guaranteed no-op.
    let (eligible_indices, options) = hand_card_effect_choices(
        &player.hand,
        |card_id| {
            is_action_card(card_id)
                && mk_data::cards::get_card(card_id.as_str()).is_some_and(|def| {
                    !matches!(def.powered_effect, CardEffect::MagicTalentPowered)
                        || is_resolvable(state, player_idx, &def.powered_effect)
                })
        },
        |card_id| {
            mk_data::cards::get_card(card_id.as_str())
                .map(|def| {
                    let effect = crate::skills::skills_complex::apply_shapeshift_for_card(
                        state,
                        player_idx,
                        card_id.as_str(),
                        &def.powered_effect,
                    );
                    boost_card_effect(&effect, bonus)
                })
                .unwrap_or(CardEffect::Noop)
        },
    );

    resolve_choice_options(
        eligible_indices,
        options,
        |hand_idx, boosted_effect| {
            let boosted_card_id = move_boost_target_to_play_area(state, player_idx, hand_idx);
            ResolveResult::DecomposedWithSource(vec![QueuedEffect {
                effect: boosted_effect,
                source_card_id: boosted_card_id,
            }])
        },
        |eligible_hand_indices| ChoiceResolution::BoostTarget {
            eligible_hand_indices,
        },
    )
}

/// Colors a Mana Draw / Mana Pull die may be set to: any basic color or black, never gold
/// (Mana Draw S6). Black tokens stay limited by the normal day/night rules.
const MANA_DRAW_COLORS: [ManaColor; 5] = [
    ManaColor::Red,
    ManaColor::Blue,
    ManaColor::Green,
    ManaColor::White,
    ManaColor::Black,
];

/// Mana Draw / Mana Pull powered: take `dice_count` Source dice one at a time.
///
/// Each step lets the player pick a die still in the Source (depleted dice included,
/// Mana Draw S7), then pick its new color. A later step sees the dice already taken, and
/// is skipped when none remain, so Mana Pull still resolves with one die (Mana Pull O2).
pub(super) fn apply_mana_draw_powered(
    state: &GameState,
    dice_count: u32,
    tokens_per_die: u32,
) -> ResolveResult {
    if dice_count > 1 {
        return ResolveResult::Decomposed(vec![
            CardEffect::ManaDrawPowered {
                dice_count: 1,
                tokens_per_die,
            },
            CardEffect::ManaDrawPowered {
                dice_count: dice_count - 1,
                tokens_per_die,
            },
        ]);
    }
    if dice_count == 0 {
        return ResolveResult::Skipped;
    }

    resolve_eligible_noop_choice(
        mana_draw_takeable_dice(state),
        |(die_id, _)| {
            let (options, resolution) = mana_draw_color_choice(die_id, tokens_per_die);
            ResolveResult::NeedsChoiceWith(options, resolution)
        },
        |dice| {
            let (die_ids, die_colors) = dice.into_iter().unzip();
            ChoiceResolution::ManaDrawDieSelect {
                die_ids,
                die_colors,
                tokens_per_die,
            }
        },
    )
}

/// Source dice Mana Draw can take, one per distinguishable die.
///
/// Dice with the same color and depletion are interchangeable, so only the first of each is
/// offered. Taken, used, stored, and claimed dice are excluded by `is_in_source`.
pub(super) fn mana_draw_takeable_dice(state: &GameState) -> Vec<(SourceDieId, ManaColor)> {
    let mut seen: Vec<(ManaColor, bool)> = Vec::new();
    state
        .source
        .dice
        .iter()
        .filter(|die| {
            crate::mana::is_in_source(state, die)
                && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die)
        })
        .filter(|die| {
            let key = (die.color, die.is_depleted);
            let is_new = !seen.contains(&key);
            if is_new {
                seen.push(key);
            }
            is_new
        })
        .map(|die| (die.id.clone(), die.color))
        .collect()
}

/// The color step for one taken die: each option gains `tokens_per_die` tokens of its color.
pub(super) fn mana_draw_color_choice(
    die_id: SourceDieId,
    tokens_per_die: u32,
) -> (Vec<CardEffect>, ChoiceResolution) {
    let options = MANA_DRAW_COLORS
        .iter()
        .map(|&color| CardEffect::GainMana {
            color,
            amount: tokens_per_die,
        })
        .collect();
    (
        options,
        ChoiceResolution::ManaDrawTakeDie {
            die_id,
            tokens_per_die,
        },
    )
}

/// Apply a discard cost — player must discard a card, then the then_effect resolves.
///
/// For count == 1:
/// - 0 eligible cards → skip
/// - 1 eligible card → auto-discard and resolve then_effect
/// - N eligible cards → present choice with DiscardThenContinue resolution
pub(super) fn apply_discard_cost(
    state: &mut GameState,
    player_idx: usize,
    count: u32,
    filter_wounds: bool,
    wounds_only: bool,
    then_effect: &CardEffect,
) -> ResolveResult {
    let player = &state.players[player_idx];

    // Build eligible hand indices
    let eligible_indices = eligible_hand_card_indices(&player.hand, |c| {
        let is_wound = c.as_str() == CARD_WOUND;
        if wounds_only {
            is_wound
        } else if filter_wounds {
            !is_wound
        } else {
            true
        }
    });

    if count == 1 {
        let options = vec![then_effect.clone(); eligible_indices.len()];
        resolve_choice_options(
            eligible_indices,
            options,
            |idx, effect| {
                // Auto-discard the only eligible card
                let player = &mut state.players[player_idx];
                move_hand_card_to_destination(player, idx, HandCardDestination::Discard);
                ResolveResult::Decomposed(vec![effect])
            },
            |eligible_indices| ChoiceResolution::DiscardThenContinue {
                eligible_indices,
                destination: HandCardDestination::Discard,
            },
        )
    } else {
        // Multi-card discard: not yet implemented, skip for Phase 2
        ResolveResult::Skipped
    }
}

pub(super) struct AttackWithDefeatBonusParams {
    pub amount: u32,
    pub combat_type: CombatType,
    pub element: Element,
    pub reputation_per_defeat: i32,
    pub fame_per_defeat: u32,
    pub armor_reduction_per_defeat: u32,
}

pub(super) fn apply_attack_with_defeat_bonus(
    state: &mut GameState,
    player_idx: usize,
    params: AttackWithDefeatBonusParams,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    let AttackWithDefeatBonusParams {
        amount,
        combat_type,
        element,
        reputation_per_defeat,
        fame_per_defeat,
        armor_reduction_per_defeat,
    } = params;
    // Step 1: Apply the attack via normal GainAttack logic
    let attack_outcome = apply_gain_attack_with_outcome(
        state,
        player_idx,
        amount,
        combat_type,
        element,
        source_card_id,
    );
    if matches!(attack_outcome.result, ResolveResult::Skipped) {
        return ResolveResult::Skipped;
    }

    // Step 2: Register a tracker for per-enemy-defeated bonuses
    let tracker = AttackDefeatFameTracker {
        source_card_id: source_card_id.cloned(),
        attack_type: attack_outcome.effective_combat_type,
        element: AttackElement::from(attack_outcome.effective_element),
        amount,
        remaining: amount,
        fame: 0,
        reputation_per_defeat: if reputation_per_defeat != 0 {
            Some(reputation_per_defeat)
        } else {
            None
        },
        fame_per_defeat: if fame_per_defeat != 0 {
            Some(fame_per_defeat)
        } else {
            None
        },
        armor_reduction_per_defeat: if armor_reduction_per_defeat != 0 {
            Some(armor_reduction_per_defeat)
        } else {
            None
        },
    };

    // Add to deferred pending as AttackDefeatFame
    let player = &mut state.players[player_idx];
    let mut found = false;
    for d in player.pending.deferred.iter_mut() {
        if let DeferredPending::AttackDefeatFame(trackers) = d {
            if !trackers.is_full() {
                trackers.push(tracker.clone());
            }
            found = true;
            break;
        }
    }
    if !found && !player.pending.deferred.is_full() {
        let mut trackers = arrayvec::ArrayVec::new();
        trackers.push(tracker);
        player
            .pending
            .deferred
            .push(DeferredPending::AttackDefeatFame(trackers));
    }

    attack_outcome.result
}
