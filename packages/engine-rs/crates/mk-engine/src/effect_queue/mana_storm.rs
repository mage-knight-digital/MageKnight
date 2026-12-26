//! Mana Storm's source-die and reroll workflow.
//! Preserve source-die order, RNG consumption, pending representation and undo boundaries.

use super::utils::{available_basic_source_dice, gain_crystal_color, resolve_eligible_noop_choice};
use super::ResolveResult;
use crate::undo::UndoStack;
use mk_data::cards::CARD_MANA_STORM;
use mk_types::enums::{BasicManaColor, ManaColor};
use mk_types::ids::{CardId, SourceDieId};
use mk_types::modifier::{
    ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::ChoiceResolution;
use mk_types::state::GameState;

pub(super) fn apply_mana_storm_basic(
    state: &mut GameState,
    player_idx: usize,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    resolve_eligible_noop_choice(
        available_basic_source_dice(state),
        |(die_id, color)| {
            // Auto-select: gain crystal + reroll
            gain_crystal_and_reroll(state, player_idx, &die_id, color, undo.as_deref_mut());
            ResolveResult::Applied
        },
        |eligible_dice| {
            let (die_ids, die_colors) = eligible_dice.into_iter().unzip();
            ChoiceResolution::ManaStormDieSelect {
                die_ids,
                die_colors,
            }
        },
    )
}

pub(super) fn apply_mana_storm_powered(
    state: &mut GameState,
    player_idx: usize,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    // Depleted dice are still in the Source. Dice already taken are not.
    let die_ids: Vec<SourceDieId> = state
        .source
        .dice
        .iter()
        .filter(|die| {
            crate::mana::is_in_source(state, die)
                && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die)
        })
        .map(|die| die.id.clone())
        .collect();
    for die_id in &die_ids {
        crate::mana::reroll_die(&mut state.source, die_id, state.time_of_day, &mut state.rng);
    }
    if !die_ids.is_empty() {
        if let Some(stack) = undo.as_mut() {
            stack.set_checkpoint();
        }
    }

    // Push 3x ExtraSourceDie + BlackAsAnyColor + GoldAsAnyColor modifiers
    let modifiers = vec![
        ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        ModifierEffect::RuleOverride {
            rule: RuleOverride::BlackAsAnyColor,
        },
        ModifierEffect::RuleOverride {
            rule: RuleOverride::GoldAsAnyColor,
        },
    ];
    let player_id = state.players[player_idx].id.clone();
    for mod_effect in modifiers {
        crate::modifiers::push_modifier(
            state,
            player_idx,
            CARD_MANA_STORM,
            ModifierSource::Card {
                card_id: CardId::from(CARD_MANA_STORM),
                player_id: player_id.clone(),
            },
            ModifierDuration::Turn,
            ModifierScope::SelfScope,
            mod_effect,
        );
    }
    ResolveResult::Applied
}

fn gain_crystal_and_reroll(
    state: &mut GameState,
    player_idx: usize,
    die_id: &SourceDieId,
    color: BasicManaColor,
    undo: Option<&mut UndoStack>,
) {
    gain_crystal_color(state, player_idx, color);
    crate::mana::reroll_die(&mut state.source, die_id, state.time_of_day, &mut state.rng);
    if let Some(stack) = undo {
        stack.set_checkpoint();
    }
}

pub(super) fn select_die(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    die_ids: &[SourceDieId],
    die_colors: &[BasicManaColor],
    undo: Option<&mut UndoStack>,
) -> bool {
    let Some((die_id, &color)) = die_ids.get(choice_index).zip(die_colors.get(choice_index)) else {
        return false;
    };
    if !state.source.dice.iter().any(|die| die.id == *die_id
        && die.color == ManaColor::from(color) && !die.is_depleted
        && crate::mana::is_in_source(state, die)) {
        return false;
    }
    gain_crystal_and_reroll(state, player_idx, die_id, color, undo);
    true
}

pub(super) fn is_basic_resolvable(state: &GameState) -> bool {
    state.source.dice.iter().any(|d| {
        crate::mana::is_in_source(state, d)
            && !d.is_depleted
            && matches!(
                d.color,
                ManaColor::Red | ManaColor::Blue | ManaColor::Green | ManaColor::White
            )
    })
}

pub(crate) fn describe_mana_storm_die(color: BasicManaColor) -> String {
    format!("Take {:?} die", color)
}
