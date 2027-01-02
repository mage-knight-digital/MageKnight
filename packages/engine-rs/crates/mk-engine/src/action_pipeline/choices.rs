//! Choice resolution handlers (circlet, maximal effect, level-up, end-turn effects, etc.).

use arrayvec::ArrayVec;
use mk_data::cards::CARD_WOUND;
use mk_types::ids::{CardId, SkillId};
use mk_types::pending::ActivePending;
use mk_types::state::*;

use crate::undo::UndoStack;
use crate::{effect_queue, end_turn, mana};

use super::{ApplyError, ApplyResult};
use super::turn_flow;
use crate::skills::activation as skills;
use super::units;
use crate::skills::skills_interactive;


// Card play, move, explore, challenge delegated to turn_flow module

pub(super) fn apply_resolve_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    // Check if this is a DeepMineChoice (handled separately from standard Choice)
    if let Some(ActivePending::DeepMineChoice { ref colors }) =
        state.players[player_idx].pending.active
    {
        if choice_index >= colors.len() {
            return Err(ApplyError::InternalError(
                "DeepMineChoice: invalid choice index".into(),
            ));
        }
        let color = colors[choice_index];
        state.players[player_idx].pending.active = None;
        mana::gain_crystal(&mut state.players[player_idx], color);
        if let Some(res) = super::sites::resume_end_turn_if_active(state, player_idx, undo_stack) {
            return res;
        }
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }

    // Check if this is a SourceOpeningDieChoice (end-turn settlement, handled without EffectQueue)
    if matches!(
        state.players[player_idx].pending.active,
        Some(ActivePending::SourceOpeningDieChoice { .. })
    ) {
        return skills_interactive::apply_resolve_source_opening_die_choice(
            state,
            player_idx,
            choice_index,
        );
    }

    // Check if this is a UnitAbilityChoice
    if let Some(ActivePending::UnitAbilityChoice { .. }) =
        state.players[player_idx].pending.active
    {
        return units::apply_resolve_unit_ability_choice(
            state,
            player_idx,
            choice_index,
            undo_stack,
        );
    }

    // Check if this is a SelectCombatEnemy
    if let Some(ActivePending::SelectCombatEnemy { .. }) =
        state.players[player_idx].pending.active
    {
        return units::apply_resolve_select_enemy(
            state,
            player_idx,
            choice_index,
            undo_stack,
        );
    }

    // Capture skill_id and borrowed flag before resolving (pending is consumed)
    let (skill_id_for_flip, is_borrowed_skill) = if let Some(ActivePending::Choice(ref pc)) =
        state.players[player_idx].pending.active
    {
        (
            pc.skill_id.clone(),
            matches!(pc.resolution, mk_types::pending::ChoiceResolution::BorrowedSkill),
        )
    } else {
        (None, false)
    };

    effect_queue::resolve_pending_choice_with_undo(state, player_idx, choice_index, Some(undo_stack)).map_err(|e| {
        ApplyError::InternalError(format!("resolve_pending_choice failed: {:?}", e))
    })?;

    crate::skills::choices::after_resolution(
        state,
        player_idx,
        skill_id_for_flip.as_ref(),
        is_borrowed_skill,
        choice_index,
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(super) fn apply_resolve_circlet_of_proficiency(
    state: &mut GameState,
    player_idx: usize,
    selection_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ActivePending;

    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::CircletOfProficiency(c)) => c,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "ResolveCircletOfProficiency: no active CircletOfProficiency pending".to_string(),
            ));
        }
    };

    if selection_index >= pending.available_skills.len() {
        state.players[player_idx].pending.active =
            Some(ActivePending::CircletOfProficiency(pending));
        return Err(ApplyError::InternalError(
            "ResolveCircletOfProficiency: selection_index out of range".to_string(),
        ));
    }

    let skill_id = &pending.available_skills[selection_index];

    match pending.mode {
        mk_types::pending::EffectMode::Basic => {
            // One-shot borrowed use: dispatch through the skill owner without marking cooldowns.
            match skills::apply_borrowed_skill(state, player_idx, skill_id, undo_stack) {
                Ok(result) => return Ok(result),
                Err(err) => {
                    state.players[player_idx].pending.active =
                        Some(ActivePending::CircletOfProficiency(pending));
                    return Err(err);
                }
            }
        }
        mk_types::pending::EffectMode::Powered => {
            let pos_result = if mk_data::skills::get_skill(skill_id.as_str()).is_none() {
                Err("ResolveCircletOfProficiency: unknown skill")
            } else if state.players[player_idx].skills.contains(skill_id) {
                Err("ResolveCircletOfProficiency: player already owns skill")
            } else {
                state
                    .offers
                    .common_skills
                    .iter()
                    .position(|s| s == skill_id)
                    .ok_or("ResolveCircletOfProficiency: skill not in common_skills offer")
            };

            let pos = match pos_result {
                Ok(pos) => pos,
                Err(msg) => {
                    state.players[player_idx].pending.active =
                        Some(ActivePending::CircletOfProficiency(pending));
                    return Err(ApplyError::InternalError(msg.to_string()));
                }
            };

            // Permanent acquisition: remove from common pool, then add skill to player
            let skill_id_clone = skill_id.clone();
            state.offers.common_skills.remove(pos);
            on_skill_acquired(state, player_idx, &skill_id_clone, Some(undo_stack));
        }
    }

    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: vec![] })
}


pub(super) fn apply_resolve_maximal_effect(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ActivePending;

    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::MaximalEffect(m)) => m,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "ResolveMaximalEffect: no active MaximalEffect pending".to_string(),
            ));
        }
    };

    let player = &mut state.players[player_idx];
    if hand_index >= player.hand.len() {
        player.pending.active = Some(ActivePending::MaximalEffect(pending));
        return Err(ApplyError::InternalError(
            "ResolveMaximalEffect: hand index out of range".to_string(),
        ));
    }

    // Remove the selected card from hand
    let card_id = player.hand.remove(hand_index);
    player.removed_cards.push(card_id.clone());

    // Get the card's effect
    let card_def = mk_data::cards::get_card(card_id.as_str())
        .ok_or_else(|| ApplyError::InternalError(format!(
            "ResolveMaximalEffect: card {} not found", card_id.as_str()
        )))?;
    let raw_effect = crate::card_payment::card_mode_effect(&card_def, pending.effect_kind).clone();
    let effect = crate::skills::skills_complex::consume_shapeshift_for_card(
        state,
        player_idx,
        card_id.as_str(),
        raw_effect,
    );

    // Resolve the effect multiplied times
    let effects: Vec<effect_queue::QueuedEffect> = (0..pending.multiplier)
        .map(|_| effect_queue::QueuedEffect {
            effect: effect.clone(),
            source_card_id: Some(card_id.clone()),
        })
        .collect();
    effect_queue::continuation::run_effects(
        state,
        player_idx,
        effects,
        effect_queue::continuation::PendingChoiceAttribution::card(card_id),
        Some(undo_stack),
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(super) fn resolve_choice_to_apply(
    res: Result<(), effect_queue::ResolveChoiceError>,
) -> Result<ApplyResult, ApplyError> {
    match res {
        Ok(()) => Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        }),
        Err(effect_queue::ResolveChoiceError::InternalError(msg)) => {
            Err(ApplyError::InternalError(msg))
        }
        Err(other) => Err(ApplyError::InternalError(format!("{other:?}"))),
    }
}

/// Shared side effects when `player_idx` permanently acquires `skill_id`.
pub(crate) fn on_skill_acquired(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    undo_stack: Option<&mut UndoStack>,
) {
    let already_owned = state.players[player_idx].skills.contains(skill_id);
    debug_assert!(
        !already_owned,
        "on_skill_acquired: duplicate skill acquisition ({})",
        skill_id.as_str()
    );
    if already_owned {
        return;
    }
    state.players[player_idx].skills.push(skill_id.clone());
    skills::push_passive_skill_modifiers(state, player_idx, skill_id);
    let mut revealed_hidden_or_rng =
        skills_interactive::init_master_of_chaos_if_needed(state, player_idx, skill_id);

    if skill_id.as_str() == mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY {
        let count = 2.min(state.decks.unit_deck.len());
        for _ in 0..count {
            let unit_id = state.decks.unit_deck.remove(0);
            crate::volkare::push_unit_offer(state, unit_id);
        }
        if count > 0 {
            revealed_hidden_or_rng = true;
        }
    }

    if revealed_hidden_or_rng {
        if let Some(stack) = undo_stack {
            stack.set_checkpoint();
        }
    }
}

/// In 1-player Volkare's Return (#506), after each player level-up Skill gain,
/// add 1 random skill from Volkare's unused Hero skill pool to `offers.common_skills`.
fn maybe_add_volkare_solo_common_skill(state: &mut GameState) {
    if state.players.len() != 1 {
        return;
    }
    let Some(ref mut volkare) = state.volkare else {
        return;
    };
    if volkare.extra_hero_skills.is_empty() {
        return;
    }
    if let Some(idx) = state.rng.random_index(volkare.extra_hero_skills.len()) {
        let skill = volkare.extra_hero_skills.remove(idx);
        state.offers.common_skills.push(skill);
    }
}

/// Whether `skill_id` may be selected from `offers.common_skills` on level-up.
///
/// Only another hero's skill token may be taken (*Circlet of Proficiency* bypasses this).
pub(crate) fn is_common_pool_skill_selectable_for_level_up(
    hero: mk_types::enums::Hero,
    skill_id: &SkillId,
) -> bool {
    !mk_data::skills::get_hero_skill_ids(hero).contains(&skill_id.as_str())
}

/// Suppress Master of Chaos's next-turn free rotation when acquired during
/// end-of-turn `LevelUpRewards`, without affecting mid-turn or setup acquisitions.
fn mark_master_of_chaos_acquired_at_level_up(
    state: &mut GameState,
    player_idx: usize,
    chosen_skill: &SkillId,
) {
    let player = &mut state.players[player_idx];
    if chosen_skill.as_str() == mk_data::skills::SKILL_KRANG_MASTER_OF_CHAOS
        && player.end_turn_step == EndTurnStage::LevelUpRewards
    {
        player
            .skill_cooldowns
            .used_this_turn
            .push(chosen_skill.clone());
    }
}

/// Step 1: Choose a skill from drawn pair or common pool.
/// If from common pool, the AA is auto-resolved (forced lowest position).
/// If from drawn pair, transitions to SelectAdvancedAction phase.
pub(super) fn apply_choose_level_up_skill(
    state: &mut GameState,
    player_idx: usize,
    skill_index: usize,
    from_common_pool: bool,
) -> Result<ApplyResult, ApplyError> {
    let reward = match state.players[player_idx].pending.active.take() {
        Some(mk_types::pending::ActivePending::LevelUpReward(r))
            if r.phase == mk_types::pending::LevelUpRewardPhase::SelectSkill => r,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "ChooseLevelUpSkill: no active LevelUpReward in SelectSkill phase".into(),
            ));
        }
    };

    if from_common_pool {
        // Pick from common pool — add BOTH drawn skills back to common pool
        if skill_index >= state.offers.common_skills.len() {
            state.players[player_idx].pending.active =
                Some(mk_types::pending::ActivePending::LevelUpReward(reward));
            return Err(ApplyError::InternalError(format!(
                "ChooseLevelUpSkill: common pool index {} out of range (len {})",
                skill_index,
                state.offers.common_skills.len()
            )));
        }
        if !is_common_pool_skill_selectable_for_level_up(
            state.players[player_idx].hero,
            &state.offers.common_skills[skill_index],
        ) {
            state.players[player_idx].pending.active =
                Some(mk_types::pending::ActivePending::LevelUpReward(reward));
            return Err(ApplyError::InternalError(format!(
                "ChooseLevelUpSkill: cannot take own hero skill '{}' from common pool",
                state.offers.common_skills[skill_index]
            )));
        }
        let chosen_skill = state.offers.common_skills.remove(skill_index);
        on_skill_acquired(state, player_idx, &chosen_skill, None);
        mark_master_of_chaos_acquired_at_level_up(state, player_idx, &chosen_skill);
        for skill in reward.drawn_skills.iter() {
            state.offers.common_skills.push(skill.clone());
        }
        maybe_add_volkare_solo_common_skill(state);

        // Auto-resolve AA: forced lowest position (skipped during Higher-Level Start draft,
        // where players draft AAs from their personal pool instead of the common offer).
        let mut events = Vec::new();
        let skip_offer_aa = state.round_phase == mk_types::enums::RoundPhase::TacticsSelection
            && state.scenario_config.higher_level_draft;
        if !skip_offer_aa {
            if let Some(aa) = state.offers.advanced_actions.pop() {
                events.push(mk_types::events::GameEvent::CardGained {
                    player_id: state.players[player_idx].id.clone(),
                    card_id: aa.clone(),
                });
                state.players[player_idx].deck.insert(0, aa);
                mk_data::offers::replenish_offer_top(
                    &mut state.offers.advanced_actions,
                    &mut state.decks.advanced_action_deck,
                );
            }
        }

        // Done — check for more rewards or advance turn
        finish_level_up(state, player_idx, events)
    } else {
        // Pick from drawn pair — transition to SelectAdvancedAction phase
        if skill_index >= reward.drawn_skills.len() {
            let len = reward.drawn_skills.len();
            state.players[player_idx].pending.active =
                Some(mk_types::pending::ActivePending::LevelUpReward(reward));
            return Err(ApplyError::InternalError(format!(
                "ChooseLevelUpSkill: drawn skill index {} out of range (len {})",
                skill_index,
                len
            )));
        }
        let chosen_skill = reward.drawn_skills[skill_index].clone();
        on_skill_acquired(state, player_idx, &chosen_skill, None);
        mark_master_of_chaos_acquired_at_level_up(state, player_idx, &chosen_skill);
        // Add unchosen drawn skills to common pool
        for (i, skill) in reward.drawn_skills.iter().enumerate() {
            if i != skill_index {
                state.offers.common_skills.push(skill.clone());
            }
        }
        maybe_add_volkare_solo_common_skill(state);

        let skip_offer_aa = state.offers.advanced_actions.is_empty()
            || (state.round_phase == mk_types::enums::RoundPhase::TacticsSelection
                && state.scenario_config.higher_level_draft);
        if skip_offer_aa {
            return finish_level_up(state, player_idx, Vec::new());
        }

        // Transition to AA selection phase
        state.players[player_idx].pending.active =
            Some(mk_types::pending::ActivePending::LevelUpReward(
                mk_types::pending::PendingLevelUpReward {
                    level: reward.level,
                    drawn_skills: ArrayVec::new(), // no longer needed
                    phase: mk_types::pending::LevelUpRewardPhase::SelectAdvancedAction,
                },
            ));

        Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        })
    }
}

/// Step 2: Choose an AA from the offer (only when skill was from drawn pair).
pub(super) fn apply_choose_level_up_advanced_action(
    state: &mut GameState,
    player_idx: usize,
    advanced_action_id: &CardId,
) -> Result<ApplyResult, ApplyError> {
    // Validate we're in the right phase
    match state.players[player_idx].pending.active.take() {
        Some(mk_types::pending::ActivePending::LevelUpReward(r))
            if r.phase == mk_types::pending::LevelUpRewardPhase::SelectAdvancedAction => {}
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "ChooseLevelUpAdvancedAction: no active SelectAdvancedAction pending".into(),
            ));
        }
    }

    // Take the AA from the offer
    if let Some((aa, _)) = mk_data::offers::take_from_offer(
        &mut state.offers.advanced_actions,
        &mut state.decks.advanced_action_deck,
        advanced_action_id.as_str(),
    ) {
        state.players[player_idx].deck.insert(0, aa);
    }

    finish_level_up(state, player_idx, Vec::new())
}

/// Shared finish: check for more level-up rewards or advance turn.
fn finish_level_up(
    state: &mut GameState,
    player_idx: usize,
    mut events: Vec<mk_types::events::GameEvent>,
) -> Result<ApplyResult, ApplyError> {
    if state.round_phase == mk_types::enums::RoundPhase::TacticsSelection {
        if end_turn::promote_level_up_reward(&mut state.players[player_idx]) {
            return Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events,
            });
        }
        if state.scenario_config.higher_level_draft {
            crate::higher_level_draft::begin_higher_level_draft(state, player_idx);
            return Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events,
            });
        }
        // Initial quick-start rewards advance in seat order without touching reversed tactic order.
        for player in &mut state.players[(player_idx + 1)..] {
            if end_turn::promote_level_up_reward(player) {
                break;
            }
        }
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events,
        });
    }

    let turn_result = end_turn::finish_end_turn_after_level_ups(state, player_idx);
    let mut result = turn_flow::end_turn_result_to_apply(Ok(turn_result), state)?;
    events.append(&mut result.events);
    result.events = events;
    Ok(result)
}


// end_turn, announce_end_of_round delegated to turn_flow module

pub(super) fn apply_resolve_card_end_turn_effect(
    state: &mut GameState,
    player_idx: usize,
    decision: mk_types::legal_action::CardEndTurnDecision,
) -> Result<ApplyResult, ApplyError> {
    // Extract the pending card effect.
    let version = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::CardEndTurnEffect(p)) => p,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "ResolveCardEndTurnEffect: no card end-turn effect pending".into(),
            ));
        }
    };

    use mk_types::effect::CardEndTurnEffect;
    use mk_types::legal_action::CardEndTurnDecision;

    let resolution = match (version.effect, decision) {
        (
            CardEndTurnEffect::OfferDiscardReclaim { allow_wounds },
            CardEndTurnDecision::SelectDiscard { discard_index },
        ) => {
            let Some(idx) = discard_index else {
                state.players[player_idx].pending.active =
                    Some(ActivePending::CardEndTurnEffect(version));
                return Err(ApplyError::InternalError(
                    "ResolveCardEndTurnEffect: discard_index is required for SelectDiscard".into(),
                ));
            };
            let player = &mut state.players[player_idx];
            let eligible = player
                .hand
                .get(idx)
                .is_some_and(|card| allow_wounds || card.as_str() != CARD_WOUND);
            if !eligible {
                player.pending.active = Some(ActivePending::CardEndTurnEffect(version));
                return Err(ApplyError::InternalError(
                    "ResolveCardEndTurnEffect: selected hand card is not eligible".into(),
                ));
            }
            let Some(play_idx) = player
                .play_area
                .iter()
                .position(|card| card == &version.source_card_id)
            else {
                player.pending.active = Some(ActivePending::CardEndTurnEffect(version));
                return Err(ApplyError::InternalError(
                    "ResolveCardEndTurnEffect: source card is not in the play area".into(),
                ));
            };
            let discarded = player.hand.remove(idx);
            player.discard.push(discarded);
            let reclaimed = player.play_area.remove(play_idx);
            player.hand.push(reclaimed);
            Ok(())
        }
        (CardEndTurnEffect::OfferDiscardReclaim { .. }, CardEndTurnDecision::Skip) => Ok(()),
        (
            CardEndTurnEffect::OfferDeckPlacement {
                destination,
                requires_non_empty_deck,
            },
            CardEndTurnDecision::Accept,
        ) => {
            let player = &mut state.players[player_idx];
            if requires_non_empty_deck && player.deck.is_empty() {
                player.pending.active = Some(ActivePending::CardEndTurnEffect(version));
                return Err(ApplyError::InternalError(
                    "ResolveCardEndTurnEffect: deck placement requires a non-empty deck".into(),
                ));
            }
            let Some(idx) = player
                .play_area
                .iter()
                .position(|card| card == &version.source_card_id)
            else {
                player.pending.active = Some(ActivePending::CardEndTurnEffect(version));
                return Err(ApplyError::InternalError(
                    "ResolveCardEndTurnEffect: source card is not in the play area".into(),
                ));
            };
            let card = player.play_area.remove(idx);
            match destination {
                mk_types::effect::CardDeckPosition::Top => player.deck.insert(0, card),
                mk_types::effect::CardDeckPosition::Bottom => player.deck.push(card),
            }
            Ok(())
        }
        (CardEndTurnEffect::OfferDeckPlacement { .. }, CardEndTurnDecision::Skip) => Ok(()),
        _ => {
            state.players[player_idx].pending.active = Some(ActivePending::CardEndTurnEffect(version));
            return Err(ApplyError::InternalError(
                "ResolveCardEndTurnEffect: decision does not match the pending effect".into(),
            ));
        }
    };
    resolution?;

    // Resume end_turn flow
    turn_flow::end_turn_result_to_apply(end_turn::end_turn(state, player_idx), state)
}


pub(super) fn apply_resolve_banner_protection(
    state: &mut GameState,
    player_idx: usize,
    remove_all: bool,
) -> Result<ApplyResult, ApplyError> {
    if !matches!(
        state.players[player_idx].pending.active,
        Some(ActivePending::BannerProtectionChoice)
    ) {
        return Err(ApplyError::InternalError(
            "ResolveBannerProtection: no active BannerProtectionChoice pending".to_string(),
        ));
    }

    // Clear pending
    state.players[player_idx].pending.active = None;

    if remove_all {
        let wounds = state.players[player_idx].wounds_received_this_turn;

        // Remove wounds from hand
        for _ in 0..wounds.hand {
            if let Some(idx) = state.players[player_idx]
                .hand
                .iter()
                .position(|c| c.as_str() == CARD_WOUND)
            {
                state.players[player_idx].hand.remove(idx);
            }
        }

        // Remove wounds from discard
        for _ in 0..wounds.discard {
            if let Some(idx) = state.players[player_idx]
                .discard
                .iter()
                .position(|c| c.as_str() == CARD_WOUND)
            {
                state.players[player_idx].discard.remove(idx);
            }
        }
    }

    // Resume forfeit cleanup when BannerProtectionChoice was triggered during ForfeitTurn
    // (`end_turn_step == Start`); normal EndTurn advances to `SourceOpening` before prompting.
    let result = if state.players[player_idx].end_turn_step == EndTurnStage::Start {
        end_turn::finish_forfeit_turn_after_banner(state, player_idx)
    } else {
        end_turn::end_turn(state, player_idx)
    };
    turn_flow::end_turn_result_to_apply(result, state)
}

pub(super) fn apply_resolve_control_over_offers(
    state: &mut GameState,
    player_idx: usize,
    remove_middle_aa: bool,
    remove_middle_spell: bool,
) -> Result<ApplyResult, ApplyError> {
    let (can_remove_middle_aa, can_remove_middle_spell) =
        match state.players[player_idx].pending.active.take() {
            Some(ActivePending::ControlOverOffers {
                can_remove_middle_aa,
                can_remove_middle_spell,
            }) => (can_remove_middle_aa, can_remove_middle_spell),
            other => {
                state.players[player_idx].pending.active = other;
                return Err(ApplyError::InternalError(
                    "ResolveControlOverOffers: no active ControlOverOffers pending".to_string(),
                ));
            }
        };

    if state.players.len() != 1
        || (remove_middle_aa && !can_remove_middle_aa)
        || (remove_middle_spell && !can_remove_middle_spell)
    {
        state.players[player_idx].pending.active = Some(ActivePending::ControlOverOffers {
            can_remove_middle_aa,
            can_remove_middle_spell,
        });
        return Err(ApplyError::InternalError(
            "ResolveControlOverOffers: invalid middle-card removal selection".to_string(),
        ));
    }

    let darkness_check =
        end_turn::end_round_with_offer_choices(state, remove_middle_aa, remove_middle_spell);
    let result = if state.game_ended {
        end_turn::EndTurnResult::GameEnded
    } else {
        end_turn::EndTurnResult::RoundEnded {
            new_round: state.round,
            darkness_check,
        }
    };
    turn_flow::end_turn_result_to_apply(Ok(result), state)
}

