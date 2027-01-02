//! Running source-attributed effects and saved continuations.
//!
//! Card rules choose the effect; this module owns only queue and pause plumbing.
//! The effect source and the pending-choice source are intentionally independent.

use mk_types::ids::{CardId, SkillId, UnitInstanceId};
use mk_types::pending::{
    ActivePending, ChoiceResolution, ContinuationEntry, PendingChoice, PendingQueue,
};
use mk_types::state::GameState;

use crate::undo::UndoStack;

use super::{DrainResult, EffectQueue, QueuedEffect};

/// Which entity owns a pending choice installed when effect draining pauses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum PendingChoiceSource {
    #[default]
    None,
    Card(CardId),
    Skill(SkillId),
    Unit(UnitInstanceId),
}

/// Attribution and optional resolution override for a pending choice installed
/// by the continuation runner. Does not alter serialized `PendingChoice` shape.
#[derive(Debug, Clone, Default)]
pub(crate) struct PendingChoiceAttribution {
    pub source: PendingChoiceSource,
    pub resolution_override: Option<ChoiceResolution>,
    pub movement_bonus_applied: bool,
}

impl PendingChoiceAttribution {
    pub(crate) fn none() -> Self {
        Self::default()
    }

    pub(crate) fn card(card_id: CardId) -> Self {
        Self {
            source: PendingChoiceSource::Card(card_id),
            resolution_override: None,
            movement_bonus_applied: false,
        }
    }

    pub(crate) fn optional_card(card_id: Option<CardId>) -> Self {
        match card_id {
            Some(id) => Self::card(id),
            None => Self::none(),
        }
    }

    pub(crate) fn skill(skill_id: SkillId) -> Self {
        Self {
            source: PendingChoiceSource::Skill(skill_id),
            resolution_override: None,
            movement_bonus_applied: false,
        }
    }

    pub(crate) fn unit(unit_instance_id: UnitInstanceId) -> Self {
        Self {
            source: PendingChoiceSource::Unit(unit_instance_id),
            resolution_override: None,
            movement_bonus_applied: false,
        }
    }

    pub(crate) fn with_resolution(mut self, resolution: ChoiceResolution) -> Self {
        self.resolution_override = Some(resolution);
        self
    }

    pub(crate) fn with_movement_bonus_applied(mut self, applied: bool) -> Self {
        self.movement_bonus_applied = applied;
        self
    }
}

/// Where execution stopped after an effect and its continuation were drained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContinuationOutcome {
    Complete,
    ChoiceInstalled,
    CustomPending,
}

/// Run an effect followed by its saved continuation, installing the same
/// legacy pending choice the caller would otherwise construct on pause.
///
/// This does not emit action events or choose undo checkpoints; those remain
/// the responsibility of the action pipeline and the existing effect queue.
pub(crate) fn run_effect(
    state: &mut GameState,
    player_idx: usize,
    effect: QueuedEffect,
    continuation: Vec<ContinuationEntry>,
    attribution: PendingChoiceAttribution,
    undo: Option<&mut UndoStack>,
) -> ContinuationOutcome {
    let mut effects = vec![effect];
    effects.extend(continuation.into_iter().map(|entry| QueuedEffect {
        effect: entry.effect,
        source_card_id: entry.source_card_id,
    }));
    run_effects(state, player_idx, effects, attribution, undo)
}

/// Run an effect followed by its saved continuation, collecting any nested
/// mana-spend colors so the caller can trigger Mana Enhancement after its own
/// powering payment.
pub(crate) fn run_effect_deferring_mana_enhancement(
    state: &mut GameState,
    player_idx: usize,
    effect: QueuedEffect,
    continuation: Vec<ContinuationEntry>,
    attribution: PendingChoiceAttribution,
    undo: Option<&mut UndoStack>,
) -> (ContinuationOutcome, Vec<mk_types::enums::ManaColor>) {
    let mut effects = vec![effect];
    effects.extend(continuation.into_iter().map(|entry| QueuedEffect {
        effect: entry.effect,
        source_card_id: entry.source_card_id,
    }));
    run_effects_internal(state, player_idx, effects, attribution, undo, true)
}

/// Resume saved entries in their original order, retaining their individual sources.
pub(crate) fn run_continuation(
    state: &mut GameState,
    player_idx: usize,
    continuation: Vec<ContinuationEntry>,
    attribution: PendingChoiceAttribution,
    undo: Option<&mut UndoStack>,
) -> ContinuationOutcome {
    let effects = continuation.into_iter().map(|entry| QueuedEffect {
        effect: entry.effect,
        source_card_id: entry.source_card_id,
    }).collect();
    run_effects(state, player_idx, effects, attribution, undo)
}

/// Keep `continuation` behind the pending that just paused resolution: inside
/// a choice or combat enemy selection, otherwise ahead of the sequence a custom
/// pending already saved in `PendingQueue::continuation`.
pub(crate) fn park_continuation(pending: &mut PendingQueue, continuation: Vec<ContinuationEntry>) {
    park_continuation_with_movement_bonus(pending, continuation, false);
}

/// Like [`park_continuation`], also preserving whether a `MovementCardBonus`
/// modifier has already been applied during the paused card resolution.
pub(crate) fn park_continuation_with_movement_bonus(
    pending: &mut PendingQueue,
    mut continuation: Vec<ContinuationEntry>,
    movement_bonus_applied: bool,
) {
    match &mut pending.active {
        Some(ActivePending::Choice(choice)) => {
            choice.continuation.append(&mut continuation);
            choice.movement_bonus_applied |= movement_bonus_applied;
        }
        Some(ActivePending::SelectCombatEnemy {
            continuation: enemy_continuation,
            ..
        }) => enemy_continuation.append(&mut continuation),
        _ => {
            continuation.append(&mut pending.continuation);
            pending.continuation = continuation;
            pending.movement_bonus_applied |= movement_bonus_applied;
        }
    }
}

/// Delay outer queue entries until an active `PendingManaOverload` finishes,
/// appending in FIFO order behind any continuation already stored on it.
pub(crate) fn park_outer_continuation(
    pending: &mut PendingQueue,
    mut continuation: Vec<ContinuationEntry>,
    movement_bonus_applied: bool,
) {
    if let Some(mo) = pending.mana_overload.as_mut() {
        mo.outer_continuation.append(&mut continuation);
        pending.movement_bonus_applied |= movement_bonus_applied;
    } else {
        park_continuation_with_movement_bonus(pending, continuation, movement_bonus_applied);
    }
}

/// Move a completed custom pending's outer sequence behind any nested pending,
/// or resume it when there is no pending left. A multi-phase pending retains it.
pub(crate) fn resume_custom_pending(
    state: &mut GameState,
    player_idx: usize,
    undo: Option<&mut UndoStack>,
) {
    let pending = &mut state.players[player_idx].pending;
    let continuation = std::mem::take(&mut pending.continuation);
    let movement_bonus_applied = std::mem::take(&mut pending.movement_bonus_applied);
    if pending.has_active() {
        // A multi-phase custom pending gets its own sequence and bonus state back unchanged.
        park_continuation_with_movement_bonus(pending, continuation, movement_bonus_applied);
    } else {
        run_continuation(
            state,
            player_idx,
            continuation,
            PendingChoiceAttribution::none().with_movement_bonus_applied(movement_bonus_applied),
            undo,
        );
    }
}

/// Drain an ordered effect sequence, installing the legacy choice on pause.
pub(crate) fn run_effects(
    state: &mut GameState,
    player_idx: usize,
    effects: Vec<QueuedEffect>,
    attribution: PendingChoiceAttribution,
    undo: Option<&mut UndoStack>,
) -> ContinuationOutcome {
    run_effects_internal(state, player_idx, effects, attribution, undo, false).0
}

fn mana_overload_target_effect(target: mk_types::pending::ManaOverloadTarget) -> mk_types::effect::CardEffect {
    use mk_types::effect::CardEffect;
    use mk_types::pending::ManaOverloadTarget;
    let amount = crate::skills::skills_interactive::MANA_OVERLOAD_BONUS;
    match target {
        ManaOverloadTarget::Move => CardEffect::GainMove { amount },
        ManaOverloadTarget::Influence => CardEffect::GainInfluence { amount },
        ManaOverloadTarget::Attack {
            combat_type,
            element,
        } => CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        },
        ManaOverloadTarget::Block { element } => CardEffect::GainBlock { amount, element },
    }
}

fn finalize_mana_overload(
    state: &mut GameState,
    player_idx: usize,
    movement_bonus_applied: bool,
    undo: Option<&mut UndoStack>,
    defer_mana_enhancement: bool,
    deferred_colors: &mut Vec<mk_types::enums::ManaColor>,
) -> ContinuationOutcome {
    let Some(mo) = state.players[player_idx].pending.mana_overload.take() else {
        return ContinuationOutcome::Complete;
    };
    let outer_movement_bonus_applied = movement_bonus_applied
        || std::mem::take(&mut state.players[player_idx].pending.movement_bonus_applied);

    if mo.targets.len() >= 2
        && crate::skills::skills_interactive::has_usable_mana_overload_for_player(
            state,
            player_idx,
            mo.marked_color,
        )
    {
        let options = mo.targets.iter().copied().map(mana_overload_target_effect).collect();
        let has_outer_continuation = !mo.outer_continuation.is_empty();
        state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: mo.source_card_id,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: mo.outer_continuation,
            movement_bonus_applied: has_outer_continuation && outer_movement_bonus_applied,
            resolution: ChoiceResolution::ManaOverloadBonusSelect {
                marked_color: mo.marked_color,
                targets: mo.targets,
            },
        }));
        return ContinuationOutcome::ChoiceInstalled;
    }

    if let [target] = mo.targets.as_slice() {
        if crate::skills::skills_interactive::consume_mana_overload_for_player(
            state,
            player_idx,
            mo.marked_color,
        ) {
            super::atomic::apply_mana_overload_target(state, player_idx, *target);
        }
    }

    if mo.outer_continuation.is_empty() {
        return ContinuationOutcome::Complete;
    }

    let outer_effects = mo
        .outer_continuation
        .into_iter()
        .map(|entry| QueuedEffect {
            effect: entry.effect,
            source_card_id: entry.source_card_id,
        })
        .collect();
    let (outcome, outer_deferred) = run_effects_internal(
        state,
        player_idx,
        outer_effects,
        PendingChoiceAttribution::none().with_movement_bonus_applied(outer_movement_bonus_applied),
        undo,
        defer_mana_enhancement,
    );
    deferred_colors.extend(outer_deferred);
    outcome
}

fn run_effects_internal(
    state: &mut GameState,
    player_idx: usize,
    effects: Vec<QueuedEffect>,
    attribution: PendingChoiceAttribution,
    mut undo: Option<&mut UndoStack>,
    defer_mana_enhancement: bool,
) -> (ContinuationOutcome, Vec<mk_types::enums::ManaColor>) {
    let mut queue = EffectQueue::new();
    queue.set_movement_bonus_applied(attribution.movement_bonus_applied);
    queue.push_continuation(effects);

    let drain_result = if defer_mana_enhancement {
        queue.drain_with_undo_deferring_mana_enhancement(state, player_idx, undo.as_deref_mut())
    } else {
        queue.drain_with_undo(state, player_idx, undo.as_deref_mut())
    };
    let mut deferred_colors = queue.take_deferred_mana_enhancement_colors();

    let outcome = match drain_result {
        DrainResult::Complete => {
            let pending = &mut state.players[player_idx].pending;
            if queue.movement_bonus_applied() && !pending.continuation.is_empty() {
                pending.movement_bonus_applied = true;
            }
            if pending.active.is_none()
                && pending.continuation.is_empty()
                && pending.mana_overload.is_some()
            {
                finalize_mana_overload(
                    state,
                    player_idx,
                    queue.movement_bonus_applied(),
                    undo,
                    defer_mana_enhancement,
                    &mut deferred_colors,
                )
            } else {
                ContinuationOutcome::Complete
            }
        }
        DrainResult::NeedsChoice {
            options,
            continuation,
            resolution,
        } => {
            let resolution = attribution.resolution_override.unwrap_or(resolution);
            let (card_id, skill_id, unit_instance_id) = match attribution.source {
                PendingChoiceSource::Card(card_id) => {
                    let resolved = if queue.paused_overrides_card_attribution
                        || matches!(
                            resolution,
                            ChoiceResolution::ManaClaimDieSelect { .. }
                                | ChoiceResolution::BoostTarget { .. }
                        )
                    {
                        queue.paused_source.clone().or(Some(card_id))
                    } else {
                        Some(card_id)
                    };
                    (resolved, None, None)
                }
                PendingChoiceSource::Skill(skill_id) => {
                    if queue.paused_source.is_some() {
                        (queue.paused_source.clone(), None, None)
                    } else {
                        (None, queue.paused_skill_id.clone().or(Some(skill_id)), None)
                    }
                }
                PendingChoiceSource::Unit(unit_instance_id) => (None, None, Some(unit_instance_id)),
                PendingChoiceSource::None => {
                    (queue.paused_source.clone(), queue.paused_skill_id.clone(), None)
                }
            };
            state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
                card_id,
                skill_id,
                unit_instance_id,
                options,
                continuation: continuation
                    .into_iter()
                    .map(|entry| ContinuationEntry {
                        effect: entry.effect,
                        source_card_id: entry.source_card_id,
                    })
                    .collect(),
                movement_bonus_applied: queue.movement_bonus_applied(),
                resolution,
            }));
            ContinuationOutcome::ChoiceInstalled
        }
        DrainResult::PendingSet => ContinuationOutcome::CustomPending,
    };
    (outcome, deferred_colors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RITUAL, CARD_MARCH};
    use mk_data::skills::{SKILL_KRANG_MASTER_OF_CHAOS, SKILL_TOVAK_MANA_OVERLOAD};
    use crate::legal_actions::enumerate_legal_actions_with_undo;
    use crate::setup::create_solo_game;
    use mk_types::effect::CardEffect;
    use mk_types::enums::{Hero, ManaColor, RoundPhase};
    use mk_types::pending::EffectMode;
    use serde_json::{json, Value};

    const EFFECT_SOURCE: &str = CARD_BLOOD_RITUAL;
    const PENDING_SOURCE: &str = CARD_BLOOD_OF_ANCIENTS;
    const CONTINUATION_SOURCE: &str = CARD_MARCH;

    #[test]
    fn game_state_without_custom_continuation_deserializes() {
        let state = create_solo_game(42, Hero::Arythea);
        let mut json = serde_json::to_value(&state).unwrap();
        for player in json["players"].as_array_mut().unwrap() {
            player["pending"].as_object_mut().unwrap().remove("continuation");
        }
        let restored: GameState = serde_json::from_value(json).unwrap();
        assert!(restored.players.iter().all(|player| player.pending.continuation.is_empty()));
    }

    #[test]
    fn mixed_source_sequence_waits_for_training_before_move() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = vec![CardId::from(CONTINUATION_SOURCE)];
        state.offers.advanced_actions.clear();
        state.decks.advanced_action_deck.clear();
        let mut undo = UndoStack::new();
        let entries = vec![
            ContinuationEntry { effect: CardEffect::Training { mode: EffectMode::Basic }, source_card_id: Some(CardId::from(EFFECT_SOURCE)) },
            ContinuationEntry { effect: CardEffect::GainMove { amount: 2 }, source_card_id: Some(CardId::from(CONTINUATION_SOURCE)) },
        ];
        assert_eq!(run_continuation(&mut state, 0, entries, PendingChoiceAttribution::none(), Some(&mut undo)), ContinuationOutcome::CustomPending);
        let Some(ActivePending::Training(training)) = &state.players[0].pending.active else { panic!("expected training") };
        assert_eq!(training.source_card_id.as_str(), EFFECT_SOURCE);
        assert_eq!(state.players[0].move_points, 0);
        assert_eq!(state.players[0].pending.continuation[0].source_card_id.as_ref().map(CardId::as_str), Some(CONTINUATION_SOURCE));
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let action = legal.actions.iter().find(|action| matches!(action, mk_types::legal_action::LegalAction::ResolveTraining { selection_index: 0 })).unwrap();
        crate::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch).unwrap();
        assert_eq!(state.players[0].move_points, 2);
        assert!(state.players[0].removed_cards.iter().any(|card| card.as_str() == CONTINUATION_SOURCE));
        assert!(state.players[0].pending.continuation.is_empty());
    }

    #[test]
    fn resumed_mana_claim_uses_its_own_source() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let entries = vec![ContinuationEntry {
            effect: CardEffect::ManaClaim { with_curse: false },
            source_card_id: Some(CardId::from(CONTINUATION_SOURCE)),
        }];
        assert_eq!(run_continuation(&mut state, 0, entries, PendingChoiceAttribution::card(CardId::from(PENDING_SOURCE)), None), ContinuationOutcome::ChoiceInstalled);
        let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else { panic!("expected choice") };
        assert_eq!(choice.card_id.as_ref().map(CardId::as_str), Some(CONTINUATION_SOURCE));
    }

    // Independent copy of the original card-local queue sequence. Keep this
    // reference only for the boundary comparison, not production dispatch.
    fn legacy_run(
        state: &mut GameState,
        undo: &mut UndoStack,
        effect: QueuedEffect,
        continuation: Vec<ContinuationEntry>,
        pending_source: Option<CardId>,
    ) -> ContinuationOutcome {
        let mut queue = EffectQueue::new();
        queue.push(effect.effect, effect.source_card_id);
        queue.push_continuation(
            continuation
                .into_iter()
                .map(|entry| QueuedEffect {
                    effect: entry.effect,
                    source_card_id: entry.source_card_id,
                })
                .collect(),
        );
        match queue.drain_with_undo(state, 0, Some(undo)) {
            DrainResult::Complete => ContinuationOutcome::Complete,
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
            } => {
                state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
                    card_id: pending_source,
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: continuation
                        .into_iter()
                        .map(|entry| ContinuationEntry {
                            effect: entry.effect,
                            source_card_id: entry.source_card_id,
                        })
                        .collect(),
                    movement_bonus_applied: false,
                    resolution,
                }));
                ContinuationOutcome::ChoiceInstalled
            }
            DrainResult::PendingSet => ContinuationOutcome::CustomPending,
        }
    }

    fn snapshot(state: &GameState, undo: &UndoStack) -> Value {
        json!({ "state": state, "legal": enumerate_legal_actions_with_undo(state, 0, undo),
            "depth": undo.depth(), "checkpoint": undo.is_checkpoint_active(), "undo": undo.peek_snapshot() })
    }

    #[test]
    fn effect_and_continuation_match_legacy_queue_boundaries() {
        let choice = CardEffect::Choice {
            options: vec![
                CardEffect::GainMana {
                    color: ManaColor::Red,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::Blue,
                    amount: 1,
                },
            ],
        };
        let auto_choice = CardEffect::Choice {
            options: vec![CardEffect::GainMove { amount: 1 }],
        };
        let cases = [
            (
                CardEffect::GainMove { amount: 1 },
                ContinuationOutcome::Complete,
            ),
            (choice, ContinuationOutcome::ChoiceInstalled),
            (auto_choice, ContinuationOutcome::Complete),
            (
                CardEffect::Training {
                    mode: EffectMode::Basic,
                },
                ContinuationOutcome::CustomPending,
            ),
            (
                CardEffect::DrawCards { count: 1 },
                ContinuationOutcome::Complete,
            ),
        ];
        for (effect, expected_outcome) in cases {
            let is_draw = matches!(effect, CardEffect::DrawCards { .. });
            let is_auto_choice =
                matches!(&effect, CardEffect::Choice { options } if options.len() == 1);
            let mut old_state = create_solo_game(42, Hero::Arythea);
            old_state.round_phase = RoundPhase::PlayerTurns;
            old_state.players[0].hand = vec![CardId::from(CONTINUATION_SOURCE)];
            old_state.players[0].play_area.push(CardId::from(EFFECT_SOURCE));
            let mut new_state = old_state.clone();
            let mut old_undo = UndoStack::new();
            old_undo.save(&old_state);
            let mut new_undo = old_undo.clone();
            let queued = QueuedEffect {
                effect,
                source_card_id: Some(CardId::from(EFFECT_SOURCE)),
            };
            let continuation = vec![ContinuationEntry {
                effect: CardEffect::GainMove { amount: 2 },
                source_card_id: Some(CardId::from(CONTINUATION_SOURCE)),
            }];
            let old = legacy_run(
                &mut old_state,
                &mut old_undo,
                queued.clone(),
                continuation.clone(),
                Some(CardId::from(PENDING_SOURCE)),
            );
            let new = run_effect(
                &mut new_state,
                0,
                queued,
                continuation,
                PendingChoiceAttribution::card(CardId::from(PENDING_SOURCE)),
                Some(&mut new_undo),
            );
            assert_eq!(old, expected_outcome);
            assert_eq!(new, old);
            assert_eq!(
                snapshot(&new_state, &new_undo),
                snapshot(&old_state, &old_undo)
            );
            if is_draw {
                assert!(new_undo.is_checkpoint_active());
                assert_eq!(new_undo.depth(), 0);
            }
            if is_auto_choice {
                assert!(new_state.event_buffer.iter().any(|event| matches!(
                    event,
                    mk_types::events::GameEvent::ChoiceResolved { card_id: Some(card_id), .. }
                        if card_id.as_str() == EFFECT_SOURCE
                )));
            }
            if let ContinuationOutcome::ChoiceInstalled = new {
                let Some(ActivePending::Choice(pending)) = &new_state.players[0].pending.active
                else {
                    panic!("expected choice")
                };
                assert_eq!(
                    pending.card_id.as_ref().map(CardId::as_str),
                    Some(PENDING_SOURCE)
                );
                assert_eq!(
                    pending.continuation[0]
                        .source_card_id
                        .as_ref()
                        .map(CardId::as_str),
                    Some(CONTINUATION_SOURCE)
                );
            }
            if let ContinuationOutcome::CustomPending = new {
                // The next effect waits until the custom pending completes.
                assert_eq!(new_state.players[0].move_points, 0);
                assert_eq!(new_state.players[0].pending.continuation.len(), 1);
                let Some(ActivePending::Training(pending)) = &new_state.players[0].pending.active else {
                    panic!("expected training")
                };
                assert_eq!(pending.source_card_id.as_str(), EFFECT_SOURCE);
                assert_eq!(new_state.players[0].pending.continuation[0].source_card_id.as_ref().map(CardId::as_str), Some(CONTINUATION_SOURCE));
            }
        }
    }

    #[test]
    fn saved_sequences_match_legacy_queue_order_and_pause() {
        let choice = CardEffect::Choice { options: vec![
            CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
            CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
        ] };
        let cases = vec![
            vec![CardEffect::GainMove { amount: 1 }, CardEffect::GainMove { amount: 2 }],
            vec![CardEffect::GainMove { amount: 1 }, choice, CardEffect::GainMove { amount: 3 }],
            vec![CardEffect::DrawCards { count: 1 }, CardEffect::GainMove { amount: 2 }],
            vec![CardEffect::Training { mode: EffectMode::Basic }, CardEffect::GainMove { amount: 2 }],
        ];
        for effects in cases {
            let mut old_state = create_solo_game(42, Hero::Arythea);
            old_state.round_phase = RoundPhase::PlayerTurns;
            old_state.players[0].hand = vec![CardId::from(CONTINUATION_SOURCE)];
            let mut new_state = old_state.clone();
            let mut old_undo = UndoStack::new();
            old_undo.save(&old_state);
            let mut new_undo = old_undo.clone();
            let entries: Vec<ContinuationEntry> = effects.into_iter().enumerate().map(|(index, effect)| {
                ContinuationEntry {
                    effect,
                    source_card_id: Some(CardId::from(if index == 0 { EFFECT_SOURCE } else { CONTINUATION_SOURCE })),
                }
            }).collect();
            let first = entries[0].clone();
            let old = legacy_run(&mut old_state, &mut old_undo,
                QueuedEffect { effect: first.effect, source_card_id: first.source_card_id },
                entries[1..].to_vec(), Some(CardId::from(PENDING_SOURCE)));
            let new = run_continuation(&mut new_state, 0, entries,
                PendingChoiceAttribution::card(CardId::from(PENDING_SOURCE)), Some(&mut new_undo));
            assert_eq!(new, old);
            assert_eq!(snapshot(&new_state, &new_undo), snapshot(&old_state, &old_undo));
        }
        let mut state = create_solo_game(42, Hero::Arythea);
        let before = serde_json::to_value(&state).unwrap();
        let outcome = run_continuation(&mut state, 0, Vec::new(), PendingChoiceAttribution::none(), None);
        assert_eq!(outcome, ContinuationOutcome::Complete);
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
    }

    #[test]
    fn source_less_pending_matches_legacy_queue() {
        let mut old_state = create_solo_game(42, Hero::Arythea);
        old_state.round_phase = RoundPhase::PlayerTurns;
        let mut new_state = old_state.clone();
        let mut old_undo = UndoStack::new();
        let mut new_undo = UndoStack::new();
        let effect = QueuedEffect {
            effect: CardEffect::Choice {
                options: vec![
                    CardEffect::GainMana {
                        color: ManaColor::Red,
                        amount: 1,
                    },
                    CardEffect::GainMana {
                        color: ManaColor::Blue,
                        amount: 1,
                    },
                ],
            },
            source_card_id: None,
        };
        let continuation = vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CONTINUATION_SOURCE)),
        }];
        let old = legacy_run(
            &mut old_state,
            &mut old_undo,
            effect.clone(),
            continuation.clone(),
            None,
        );
        let new = run_effect(
            &mut new_state,
            0,
            effect,
            continuation,
            PendingChoiceAttribution::none(),
            Some(&mut new_undo),
        );
        assert_eq!(new, ContinuationOutcome::ChoiceInstalled);
        assert_eq!(new, old);
        assert_eq!(
            snapshot(&new_state, &new_undo),
            snapshot(&old_state, &old_undo)
        );
        let Some(ActivePending::Choice(pending)) = &new_state.players[0].pending.active else {
            panic!("expected choice")
        };
        assert!(pending.card_id.is_none());
        assert_eq!(
            pending.continuation[0]
                .source_card_id
                .as_ref()
                .map(CardId::as_str),
            Some(CONTINUATION_SOURCE)
        );
    }

    #[test]
    fn skill_unit_and_resolution_override_attributions_install_expected_pending() {
        const UNIT_SOURCE: &str = "unit_inst_0";

        let choice_effect = || QueuedEffect {
            effect: CardEffect::Choice {
                options: vec![
                    CardEffect::GainMana {
                        color: ManaColor::Red,
                        amount: 1,
                    },
                    CardEffect::GainMana {
                        color: ManaColor::Blue,
                        amount: 1,
                    },
                ],
            },
            source_card_id: None,
        };

        // Skill attribution with resolution override
        let mut skill_state = create_solo_game(42, Hero::Krang);
        skill_state.round_phase = RoundPhase::PlayerTurns;
        let mut skill_undo = UndoStack::new();
        assert_eq!(
            run_effect(
                &mut skill_state,
                0,
                choice_effect(),
                Vec::new(),
                PendingChoiceAttribution::skill(SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS))
                    .with_resolution(ChoiceResolution::MasterOfChaosGoldChoice),
                Some(&mut skill_undo),
            ),
            ContinuationOutcome::ChoiceInstalled,
        );
        let Some(ActivePending::Choice(skill_pending)) = &skill_state.players[0].pending.active
        else {
            panic!("expected skill choice");
        };
        assert!(skill_pending.card_id.is_none());
        assert_eq!(
            skill_pending.skill_id.as_ref().map(SkillId::as_str),
            Some(SKILL_KRANG_MASTER_OF_CHAOS)
        );
        assert!(skill_pending.unit_instance_id.is_none());
        assert!(matches!(
            skill_pending.resolution,
            ChoiceResolution::MasterOfChaosGoldChoice
        ));

        // Unit attribution without resolution override
        let mut unit_state = create_solo_game(42, Hero::Arythea);
        unit_state.round_phase = RoundPhase::PlayerTurns;
        let mut unit_undo = UndoStack::new();
        assert_eq!(
            run_effect(
                &mut unit_state,
                0,
                choice_effect(),
                Vec::new(),
                PendingChoiceAttribution::unit(UnitInstanceId::from(UNIT_SOURCE)),
                Some(&mut unit_undo),
            ),
            ContinuationOutcome::ChoiceInstalled,
        );
        let Some(ActivePending::Choice(unit_pending)) = &unit_state.players[0].pending.active
        else {
            panic!("expected unit choice");
        };
        assert!(unit_pending.card_id.is_none());
        assert!(unit_pending.skill_id.is_none());
        assert_eq!(
            unit_pending
                .unit_instance_id
                .as_ref()
                .map(UnitInstanceId::as_str),
            Some(UNIT_SOURCE)
        );
        assert!(matches!(unit_pending.resolution, ChoiceResolution::Standard));
    }

    #[test]
    fn park_outer_continuation_appends_fifo_behind_existing_entries() {
        let mut pending = PendingQueue::new();
        pending.mana_overload = Some(mk_types::pending::PendingManaOverload {
            marked_color: ManaColor::Red,
            source_card_id: Some(CardId::from(PENDING_SOURCE)),
            targets: Vec::new(),
            outer_continuation: vec![ContinuationEntry {
                effect: CardEffect::GainMove { amount: 1 },
                source_card_id: Some(CardId::from(PENDING_SOURCE)),
            }],
        });

        park_outer_continuation(
            &mut pending,
            vec![
                ContinuationEntry {
                    effect: CardEffect::GainMove { amount: 2 },
                    source_card_id: Some(CardId::from(EFFECT_SOURCE)),
                },
                ContinuationEntry {
                    effect: CardEffect::GainMove { amount: 3 },
                    source_card_id: Some(CardId::from(CONTINUATION_SOURCE)),
                },
            ],
            false,
        );

        let mo = pending.mana_overload.expect("mana overload kept");
        let amounts: Vec<u32> = mo
            .outer_continuation
            .iter()
            .map(|entry| match entry.effect {
                CardEffect::GainMove { amount } => amount,
                ref other => panic!("expected GainMove, got {other:?}"),
            })
            .collect();
        assert_eq!(amounts, vec![1, 2, 3]);
    }

    #[test]
    fn inner_continuations_stay_scoped_inside_active_mana_overload() {
        use mk_types::legal_action::LegalAction;
        use mk_types::pending::{PendingManaOverload, SelectEnemyTemplate};
        use mk_types::state::{InteractiveSkillPayload, InteractiveSkillPlacement};

        // 1. Multi-phase Meditation inside an already-open ManaOverload scope keeps
        //    its trailing GainMove(2) in pending.continuation through every phase so
        //    it receives the +4 Green Overload bonus when Meditation completes.
        let mut state = create_solo_game(42, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_number = 1;
        state.players[0].discard = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_BLOOD_RITUAL),
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
        ];
        state.interactive_skill_center.push(InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
            owner_id: state.players[0].id.clone(),
            placement_turn: 0,
            payload: InteractiveSkillPayload::ManaOverload {
                marked_color: ManaColor::Green,
            },
        });
        state.players[0].pending.mana_overload = Some(PendingManaOverload {
            marked_color: ManaColor::Green,
            source_card_id: Some(CardId::from(PENDING_SOURCE)),
            targets: Vec::new(),
            outer_continuation: Vec::new(),
        });

        let mut undo = UndoStack::new();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Meditation { powered: true },
            Some(CardId::from(PENDING_SOURCE)),
        );
        queue.push(
            CardEffect::GainMove { amount: 2 },
            Some(CardId::from(PENDING_SOURCE)),
        );
        assert!(matches!(
            queue.drain_with_undo(&mut state, 0, Some(&mut undo)),
            DrainResult::PendingSet
        ));
        assert_eq!(state.players[0].pending.continuation.len(), 1);
        assert!(state.players[0]
            .pending
            .mana_overload
            .as_ref()
            .unwrap()
            .outer_continuation
            .is_empty());

        // Phase 1 & 2 (SelectCards): resume_custom_pending keeps continuation inner.
        for selection_index in 0..2 {
            let epoch = state.action_epoch;
            crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveMeditation {
                    selection_index,
                    place_on_top: None,
                },
                epoch,
            )
            .unwrap();
            assert_eq!(state.players[0].pending.continuation.len(), 1);
            assert!(state.players[0]
                .pending
                .mana_overload
                .as_ref()
                .unwrap()
                .outer_continuation
                .is_empty());
        }

        // Phase 3 (PlaceCards): completes Meditation, runs GainMove(2) inside Overload (+4 = 6).
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveMeditation {
                selection_index: 0,
                place_on_top: Some(true),
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 6);
        assert!(state.interactive_skill_center.is_empty());
        assert!(state.players[0].pending.mana_overload.is_none());

        // 2. park_continuation keeps Choice and SelectCombatEnemy inner continuations
        //    attached to the active pending instead of moving them to mo.outer_continuation.
        let mut choice_pending = PendingQueue::new();
        choice_pending.mana_overload = Some(PendingManaOverload {
            marked_color: ManaColor::Red,
            source_card_id: None,
            targets: Vec::new(),
            outer_continuation: Vec::new(),
        });
        choice_pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(PENDING_SOURCE)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        park_continuation(
            &mut choice_pending,
            vec![ContinuationEntry {
                effect: CardEffect::GainMove { amount: 2 },
                source_card_id: Some(CardId::from(CONTINUATION_SOURCE)),
            }],
        );
        assert!(choice_pending
            .mana_overload
            .as_ref()
            .unwrap()
            .outer_continuation
            .is_empty());
        let Some(ActivePending::Choice(choice)) = choice_pending.active else {
            panic!("expected choice pending");
        };
        assert_eq!(choice.continuation.len(), 1);

        let mut enemy_pending = PendingQueue::new();
        enemy_pending.mana_overload = Some(PendingManaOverload {
            marked_color: ManaColor::Red,
            source_card_id: None,
            targets: Vec::new(),
            outer_continuation: Vec::new(),
        });
        enemy_pending.active = Some(ActivePending::SelectCombatEnemy {
            unit_instance_id: None,
            card_id: Some(CardId::from(PENDING_SOURCE)),
            unit_mana_cost: None,
            eligible_enemy_ids: Vec::new(),
            template: SelectEnemyTemplate::new(),
            continuation: Vec::new(),
        });
        park_continuation(
            &mut enemy_pending,
            vec![ContinuationEntry {
                effect: CardEffect::GainMove { amount: 2 },
                source_card_id: Some(CardId::from(CONTINUATION_SOURCE)),
            }],
        );
        assert!(enemy_pending
            .mana_overload
            .as_ref()
            .unwrap()
            .outer_continuation
            .is_empty());
        let Some(ActivePending::SelectCombatEnemy { continuation, .. }) = enemy_pending.active
        else {
            panic!("expected select combat enemy pending");
        };
        assert_eq!(continuation.len(), 1);
    }
}
