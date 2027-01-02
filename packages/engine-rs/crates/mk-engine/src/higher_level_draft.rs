//! Shades of Tezla — "Starting at a Higher Level" pre-game draft.
//!
//! After a player finishes their initial even-level skill picks during Round 1
//! `TacticsSelection`, `begin_higher_level_draft` deals their personal drafting
//! pool (`L+2` Advanced Actions, `L+1` Units, `L` Spells, `L-1` Artifacts),
//! grants `floor((L-1)/2)` free Advanced Actions and `L * influence_per_level`
//! Influence (default 6/level), and lets them purchase upgrades before
//! shuffling their hand + newly bought cards into their starting deck and
//! handing off to the next player in seat order.

use mk_types::enums::{ALL_BASIC_MANA_COLORS, ManaColor, UnitState};
use mk_types::events::GameEvent;
use mk_types::ids::UnitInstanceId;
use mk_types::legal_action::{HigherLevelDraftAction, LegalAction};
use mk_types::pending::{ActivePending, PendingHigherLevelDraft};
use mk_types::state::{GameState, ManaToken, ManaTokenSource, PlayerUnit};

use crate::action_pipeline::{ApplyError, ApplyResult};

pub const AA_INFLUENCE_COST: u32 = 6;
pub const SPELL_INFLUENCE_COST: u32 = 9;
pub const SPELL_CRYSTAL_INFLUENCE_COST: u32 = 7;
pub const ARTIFACT_INFLUENCE_COST: u32 = 12;
pub const CRYSTAL_INFLUENCE_COST: u32 = 3;
pub const LEFTOVER_INFLUENCE_FAME_BONUS: u32 = 1;

/// Returns `true` when the player is permitted to finish the draft.
pub fn can_finish_draft(draft: &PendingHigherLevelDraft) -> bool {
    draft.free_aas_remaining == 0 || draft.drawn_aas.is_empty()
}

/// Deal the personal Higher-Level Start drafting pool and install
/// `ActivePending::HigherLevelDraft` for `player_idx`.
pub fn begin_higher_level_draft(state: &mut GameState, player_idx: usize) {
    let level = state
        .scenario_config
        .starting_level
        .clamp(1, mk_data::levels::MAX_LEVEL);
    crate::setup::ensure_artifact_deck_initialized(state);

    let aa_count = if state.scenario_config.advanced_actions_available {
        (level + 2) as usize
    } else {
        0
    }
    .min(state.decks.advanced_action_deck.len());
    let drawn_aas = state.decks.advanced_action_deck.drain(..aa_count).collect();

    let unit_count = ((level + 1) as usize).min(state.decks.unit_deck.len());
    let drawn_units = state.decks.unit_deck.drain(..unit_count).collect();

    let spell_count = if state.scenario_config.spells_available {
        level as usize
    } else {
        0
    }
    .min(state.decks.spell_deck.len());
    let drawn_spells = state.decks.spell_deck.drain(..spell_count).collect();

    let artifact_count = (level.saturating_sub(1) as usize).min(state.decks.artifact_deck.len());
    let drawn_artifacts = state.decks.artifact_deck.drain(..artifact_count).collect();

    let free_aas_remaining = level.saturating_sub(1) / 2;
    let influence_remaining = level * state.scenario_config.higher_level_influence_per_level;

    state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(
        PendingHigherLevelDraft {
            starting_level: level,
            influence_remaining,
            free_aas_remaining,
            drawn_aas,
            drawn_units,
            drawn_spells,
            drawn_artifacts,
            purchased_cards: Vec::new(),
        },
    ));
}

/// Enumerate all legal `ResolveHigherLevelDraft` actions for `player_idx`.
pub(crate) fn enumerate_higher_level_draft(
    state: &GameState,
    player_idx: usize,
    draft: &PendingHigherLevelDraft,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    if draft.free_aas_remaining > 0 {
        for index in 0..draft.drawn_aas.len() {
            actions.push(LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index },
            });
        }
    } else if draft.influence_remaining >= AA_INFLUENCE_COST {
        for index in 0..draft.drawn_aas.len() {
            actions.push(LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::BuyAdvancedAction { index },
            });
        }
    }

    if player.units.len() < crate::commerce::player_command_slots(player) {
        for (index, unit_id) in draft.drawn_units.iter().enumerate() {
            if let Some(def) = mk_data::units::get_unit(unit_id.as_str()) {
                if draft.influence_remaining >= def.influence_cost {
                    if def.requires_mana_to_recruit() {
                        for color in ALL_BASIC_MANA_COLORS {
                            if crate::mana::crystal_count(&player.crystals, color) >= 1 {
                                actions.push(LegalAction::ResolveHigherLevelDraft {
                                    action: HigherLevelDraftAction::BuyUnit {
                                        index,
                                        mana_color: Some(color),
                                    },
                                });
                            }
                        }
                    } else {
                        actions.push(LegalAction::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::BuyUnit {
                                index,
                                mana_color: None,
                            },
                        });
                    }
                }
            }
        }
    }

    for (index, spell_id) in draft.drawn_spells.iter().enumerate() {
        if draft.influence_remaining >= SPELL_INFLUENCE_COST {
            actions.push(LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::BuySpell {
                    index,
                    use_crystal: false,
                },
            });
        }
        if draft.influence_remaining >= SPELL_CRYSTAL_INFLUENCE_COST {
            if let Some(color) = mk_data::cards::get_spell_color(spell_id.as_str()) {
                if crate::mana::crystal_count(&player.crystals, color) >= 1 {
                    actions.push(LegalAction::ResolveHigherLevelDraft {
                        action: HigherLevelDraftAction::BuySpell {
                            index,
                            use_crystal: true,
                        },
                    });
                }
            }
        }
    }

    if draft.influence_remaining >= ARTIFACT_INFLUENCE_COST {
        for index in 0..draft.drawn_artifacts.len() {
            actions.push(LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::BuyArtifact { index },
            });
        }
    }

    if draft.influence_remaining >= CRYSTAL_INFLUENCE_COST {
        for color in ALL_BASIC_MANA_COLORS {
            if crate::mana::crystal_count(&player.crystals, color)
                < crate::mana::MAX_CRYSTALS_PER_COLOR
            {
                actions.push(LegalAction::ResolveHigherLevelDraft {
                    action: HigherLevelDraftAction::BuyCrystal { color },
                });
            }
        }
    }

    if can_finish_draft(draft) {
        actions.push(LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        });
    }
}

/// Apply one `HigherLevelDraftAction`, validating every invariant before mutating state.
pub(crate) fn apply_higher_level_draft(
    state: &mut GameState,
    player_idx: usize,
    action: HigherLevelDraftAction,
) -> Result<ApplyResult, ApplyError> {
    let mut draft = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::HigherLevelDraft(d)) => d,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "ResolveHigherLevelDraft: no active HigherLevelDraft pending".into(),
            ));
        }
    };

    let restore = |state: &mut GameState, draft: PendingHigherLevelDraft, msg: String| {
        state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(draft));
        Err(ApplyError::InternalError(msg))
    };

    let mut events = Vec::new();

    match action {
        HigherLevelDraftAction::ClaimFreeAdvancedAction { index } => {
            if draft.free_aas_remaining == 0 {
                return restore(
                    state,
                    draft,
                    "ClaimFreeAdvancedAction: no free advanced actions remaining".into(),
                );
            }
            if index >= draft.drawn_aas.len() {
                let len = draft.drawn_aas.len();
                return restore(
                    state,
                    draft,
                    format!("ClaimFreeAdvancedAction: index {index} out of range (len {len})"),
                );
            }
            let card_id = draft.drawn_aas.remove(index);
            draft.free_aas_remaining -= 1;
            events.push(GameEvent::CardGained {
                player_id: state.players[player_idx].id.clone(),
                card_id: card_id.clone(),
            });
            draft.purchased_cards.push(card_id);
            state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(draft));
        }

        HigherLevelDraftAction::BuyAdvancedAction { index } => {
            if draft.free_aas_remaining > 0 {
                return restore(
                    state,
                    draft,
                    "BuyAdvancedAction: must claim free advanced actions first".into(),
                );
            }
            if draft.influence_remaining < AA_INFLUENCE_COST {
                let rem = draft.influence_remaining;
                return restore(
                    state,
                    draft,
                    format!("BuyAdvancedAction: need {AA_INFLUENCE_COST} Influence, have {rem}"),
                );
            }
            if index >= draft.drawn_aas.len() {
                let len = draft.drawn_aas.len();
                return restore(
                    state,
                    draft,
                    format!("BuyAdvancedAction: index {index} out of range (len {len})"),
                );
            }
            let card_id = draft.drawn_aas.remove(index);
            draft.influence_remaining -= AA_INFLUENCE_COST;
            events.push(GameEvent::CardGained {
                player_id: state.players[player_idx].id.clone(),
                card_id: card_id.clone(),
            });
            draft.purchased_cards.push(card_id);
            state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(draft));
        }

        HigherLevelDraftAction::BuyUnit { index, mana_color } => {
            if index >= draft.drawn_units.len() {
                let len = draft.drawn_units.len();
                return restore(
                    state,
                    draft,
                    format!("BuyUnit: index {index} out of range (len {len})"),
                );
            }
            if state.players[player_idx].units.len()
                >= crate::commerce::player_command_slots(&state.players[player_idx])
            {
                return restore(
                    state,
                    draft,
                    "BuyUnit: no available command token slots".into(),
                );
            }
            let Some(unit_def) = mk_data::units::get_unit(draft.drawn_units[index].as_str()) else {
                let msg = format!("BuyUnit: unknown unit id '{}'", draft.drawn_units[index].as_str());
                return restore(state, draft, msg);
            };
            if draft.influence_remaining < unit_def.influence_cost {
                let rem = draft.influence_remaining;
                let msg = format!(
                    "BuyUnit: need {} Influence for {}, have {rem}",
                    unit_def.influence_cost, unit_def.name
                );
                return restore(state, draft, msg);
            }
            let token_color = if unit_def.requires_mana_to_recruit() {
                let Some(color) = mana_color else {
                    let msg = format!(
                        "BuyUnit: {} requires paying 1 basic crystal",
                        unit_def.name
                    );
                    return restore(state, draft, msg);
                };
                if crate::mana::crystal_count(&state.players[player_idx].crystals, color) < 1 {
                    return restore(
                        state,
                        draft,
                        format!("BuyUnit: missing required {color:?} crystal for {}", unit_def.name),
                    );
                }
                Some(color)
            } else {
                if mana_color.is_some() {
                    let msg = format!(
                        "BuyUnit: {} does not accept a mana crystal payment",
                        unit_def.name
                    );
                    return restore(state, draft, msg);
                }
                None
            };

            let unit_id = draft.drawn_units.remove(index);
            draft.influence_remaining -= unit_def.influence_cost;
            if let Some(color) = token_color {
                crate::mana::decrement_crystal_count(
                    &mut state.players[player_idx].crystals,
                    color,
                );
            }
            let instance_id =
                UnitInstanceId::from(format!("unit_{}", state.next_instance_counter));
            state.next_instance_counter += 1;
            let inst_id = instance_id.clone();
            let mana_token = token_color.map(|color| ManaToken {
                color: ManaColor::from(color),
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            state.players[player_idx].units.push(PlayerUnit {
                instance_id,
                unit_id,
                level: unit_def.level,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token,
            });
            crate::commerce::maybe_bind_overflow_to_bonds_slot(
                &mut state.players[player_idx],
                inst_id,
            );
            state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(draft));
        }

        HigherLevelDraftAction::BuySpell { index, use_crystal } => {
            if index >= draft.drawn_spells.len() {
                let len = draft.drawn_spells.len();
                return restore(
                    state,
                    draft,
                    format!("BuySpell: index {index} out of range (len {len})"),
                );
            }
            let cost = if use_crystal {
                SPELL_CRYSTAL_INFLUENCE_COST
            } else {
                SPELL_INFLUENCE_COST
            };
            if draft.influence_remaining < cost {
                let rem = draft.influence_remaining;
                return restore(
                    state,
                    draft,
                    format!("BuySpell: need {cost} Influence, have {rem}"),
                );
            }
            let spell_color = if use_crystal {
                let Some(color) = mk_data::cards::get_spell_color(draft.drawn_spells[index].as_str())
                else {
                    let msg = format!(
                        "BuySpell: spell '{}' has no matching crystal color",
                        draft.drawn_spells[index].as_str()
                    );
                    return restore(state, draft, msg);
                };
                if crate::mana::crystal_count(&state.players[player_idx].crystals, color) < 1 {
                    return restore(
                        state,
                        draft,
                        format!("BuySpell: missing required {color:?} crystal"),
                    );
                }
                Some(color)
            } else {
                None
            };

            let card_id = draft.drawn_spells.remove(index);
            draft.influence_remaining -= cost;
            if let Some(color) = spell_color {
                crate::mana::decrement_crystal_count(
                    &mut state.players[player_idx].crystals,
                    color,
                );
            }
            events.push(GameEvent::CardGained {
                player_id: state.players[player_idx].id.clone(),
                card_id: card_id.clone(),
            });
            draft.purchased_cards.push(card_id);
            state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(draft));
        }

        HigherLevelDraftAction::BuyArtifact { index } => {
            if draft.influence_remaining < ARTIFACT_INFLUENCE_COST {
                let rem = draft.influence_remaining;
                return restore(
                    state,
                    draft,
                    format!("BuyArtifact: need {ARTIFACT_INFLUENCE_COST} Influence, have {rem}"),
                );
            }
            if index >= draft.drawn_artifacts.len() {
                let len = draft.drawn_artifacts.len();
                return restore(
                    state,
                    draft,
                    format!("BuyArtifact: index {index} out of range (len {len})"),
                );
            }
            let card_id = draft.drawn_artifacts.remove(index);
            draft.influence_remaining -= ARTIFACT_INFLUENCE_COST;
            events.push(GameEvent::CardGained {
                player_id: state.players[player_idx].id.clone(),
                card_id: card_id.clone(),
            });
            draft.purchased_cards.push(card_id);
            state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(draft));
        }

        HigherLevelDraftAction::BuyCrystal { color } => {
            if draft.influence_remaining < CRYSTAL_INFLUENCE_COST {
                let rem = draft.influence_remaining;
                return restore(
                    state,
                    draft,
                    format!("BuyCrystal: need {CRYSTAL_INFLUENCE_COST} Influence, have {rem}"),
                );
            }
            if crate::mana::crystal_count(&state.players[player_idx].crystals, color)
                >= crate::mana::MAX_CRYSTALS_PER_COLOR
            {
                return restore(
                    state,
                    draft,
                    format!("BuyCrystal: {color:?} crystals already at max"),
                );
            }
            draft.influence_remaining -= CRYSTAL_INFLUENCE_COST;
            crate::mana::gain_crystal(&mut state.players[player_idx], color);
            state.players[player_idx].pending.active = Some(ActivePending::HigherLevelDraft(draft));
        }

        HigherLevelDraftAction::Finish => {
            if !can_finish_draft(&draft) {
                return restore(
                    state,
                    draft,
                    "Finish: must claim all free advanced actions before finishing".into(),
                );
            }

            if draft.influence_remaining > 0 {
                crate::fame::award_fame(state, player_idx, LEFTOVER_INFLUENCE_FAME_BONUS);
            }
            let player = &mut state.players[player_idx];
            player.deck.append(&mut player.hand);
            player.deck.append(&mut draft.purchased_cards);
            state.rng.shuffle(&mut player.deck);
            let draw_count = (player.hand_limit as usize).min(player.deck.len());
            player.hand = player.deck.drain(..draw_count).collect();

            if !draft.drawn_aas.is_empty() {
                state.decks.advanced_action_deck.append(&mut draft.drawn_aas);
                state.rng.shuffle(&mut state.decks.advanced_action_deck);
            }
            if !draft.drawn_units.is_empty() {
                state.decks.unit_deck.append(&mut draft.drawn_units);
                state.rng.shuffle(&mut state.decks.unit_deck);
            }
            if !draft.drawn_spells.is_empty() {
                state.decks.spell_deck.append(&mut draft.drawn_spells);
                state.rng.shuffle(&mut state.decks.spell_deck);
            }
            if !draft.drawn_artifacts.is_empty() {
                state.decks.artifact_deck.append(&mut draft.drawn_artifacts);
                state.rng.shuffle(&mut state.decks.artifact_deck);
            }

            for player in &mut state.players[(player_idx + 1)..] {
                if crate::end_turn::promote_level_up_reward(player) {
                    break;
                }
            }
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events,
    })
}
