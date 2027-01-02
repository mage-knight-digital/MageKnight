//! Action-pipeline event synthesis, state-delta diffing, merge ordering, and initial events.
//!
//! Encapsulates pre-action snapshotting, arm-level explicit events, `#1252`
//! instance-keyed roster diffing, `completed_combat` outcomes, transition-ordered
//! merging, `event_buffer` draining, and the `ActionTaken` fallback behind a
//! single `EventContext::capture` / `EventContext::finish` lifecycle.

use mk_types::enums::*;
use mk_types::events::{
    CardPlayMode, GameEvent, PLAYER_ELIMINATED_REASON_PORTAL_CLOSED_DAY_1,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, CombatInstanceId, PlayerId, SkillId, UnitId, UnitInstanceId};
use mk_types::legal_action::{CardEndTurnDecision, LegalAction, TacticDecisionData};
use mk_types::pending::{ActivePending, UnitAbilityChoiceOption};
use mk_types::state::{Crystals, GameState, PlayerFlags, PlayerState};

use crate::movement::player_site_type;
use crate::scoring::count_player_wounds;

pub(crate) const ACTION_TYPE_BURN_MONASTERY: &str = "BurnMonastery";

use super::ApplyResult;

const INTERACTION_HEAL: &str = "Heal";
const INTERACTION_HEAL_UNIT: &str = "HealUnit";
const INTERACTION_BUY_SPELL: &str = "BuySpell";
const INTERACTION_LEARN_ADVANCED_ACTION: &str = "LearnAdvancedAction";
/// Fallback kind emitted when a 1-target lazy `SubsetSelect` auto-confirms and clears
/// `pending.active` before `EventContext::finish()` runs (preserves replay event shape).
const SUBSET_KIND_FALLBACK: &str = "selection";

/// Arm-level event finalized after action dispatch succeeds.
enum PostActionEvent {
    SubsetSelectFirst,
    InteractSite {
        site_type: SiteType,
        healing: u32,
    },
    HealUnitAtSite {
        site_type: SiteType,
        unit_level: Option<u32>,
    },
    ActivateUnit {
        unit_id: UnitId,
        effect_description: Option<String>,
    },
    BuySpell {
        site_type: SiteType,
        card_id: CardId,
    },
    LearnAdvancedAction {
        site_type: SiteType,
        card_id: CardId,
    },
}

/// Pre-action state snapshot and explicit arm events captured before dispatch.
pub(super) struct EventContext {
    player_id: PlayerId,
    pre_position: Option<HexCoord>,
    pre_fame: i32,
    pre_combat: bool,
    pre_pvp_combat: bool,
    pre_level: u32,
    pre_wound_counts: Vec<usize>,
    pre_crystals: Vec<Crystals>,
    pre_defeated: Vec<CombatInstanceId>,
    pre_combat_garrison_raw_fame: u32,
    pre_reputations: Vec<i8>,
    pre_eliminated: Vec<bool>,
    pre_units: Vec<RosterEntry>,
    pre_skills: Vec<SkillId>,
    pre_combat_phase: Option<CombatPhase>,
    pre_events: Vec<GameEvent>,
    post_action_event: Option<PostActionEvent>,
}

impl EventContext {
    /// Snapshot pre-action state and construct explicit pre-dispatch events.
    pub(super) fn capture(state: &GameState, player_idx: usize, action: &LegalAction) -> Self {
        let player = &state.players[player_idx];
        let player_id = player.id.clone();
        let pre_position = player.position;
        let pre_fame = player.fame;
        let pre_combat = state.combat.is_some();
        let pre_pvp_combat = state.pvp_combat.is_some();
        let pre_level = player.level;
        let pre_wound_counts: Vec<usize> = state.players.iter().map(count_player_wounds).collect();
        let pre_crystals: Vec<Crystals> = state.players.iter().map(|p| p.crystals).collect();
        let pre_defeated: Vec<CombatInstanceId> = state
            .combat
            .as_ref()
            .map(|c| {
                c.enemies
                    .iter()
                    .filter(|e| e.is_defeated)
                    .map(|e| e.instance_id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let pre_combat_garrison_raw_fame = state.combat_garrison_raw_fame;
        let pre_reputations: Vec<i8> = state.players.iter().map(|p| p.reputation).collect();
        let pre_eliminated: Vec<bool> = state
            .players
            .iter()
            .map(|p| p.flags.contains(PlayerFlags::ELIMINATED))
            .collect();
        let pre_units = roster_snapshot(player);
        let pre_skills: Vec<SkillId> = player.skills.clone();
        let pre_combat_phase = state.combat.as_ref().map(|c| c.phase);

        let (pre_events, post_action_event) =
            capture_action_events(state, player_idx, &player_id, action);

        Self {
            player_id,
            pre_position,
            pre_fame,
            pre_combat,
            pre_pvp_combat,
            pre_level,
            pre_wound_counts,
            pre_crystals,
            pre_defeated,
            pre_combat_garrison_raw_fame,
            pre_reputations,
            pre_eliminated,
            pre_units,
            pre_skills,
            pre_combat_phase,
            pre_events,
            post_action_event,
        }
    }

    /// Synthesize state-delta events, merge in transition order, drain `event_buffer`,
    /// and apply the `ActionTaken` fallback when no events were emitted.
    pub(super) fn finish(
        mut self,
        state: &mut GameState,
        player_idx: usize,
        action: &LegalAction,
        result: &mut ApplyResult,
    ) {
        if let Some(post_event) = self.post_action_event.take() {
            match post_event {
                PostActionEvent::SubsetSelectFirst => {
                    let kind_label = match &state.players[player_idx].pending.active {
                        Some(ActivePending::SubsetSelection(ss)) => {
                            crate::client_state::subset_selection_kind_label(&ss.kind).to_string()
                        }
                        _ => SUBSET_KIND_FALLBACK.to_string(),
                    };
                    self.pre_events.push(GameEvent::SubsetSelectionStarted {
                        player_id: self.player_id.clone(),
                        kind: kind_label,
                    });
                }
                PostActionEvent::InteractSite { site_type, healing } => {
                    result.events.push(GameEvent::SiteInteractionCompleted {
                        player_id: self.player_id.clone(),
                        site_type,
                        interaction: INTERACTION_HEAL.into(),
                        card_id: None,
                        healing: Some(healing),
                    });
                }
                PostActionEvent::HealUnitAtSite {
                    site_type,
                    unit_level,
                } => {
                    result.events.push(GameEvent::SiteInteractionCompleted {
                        player_id: self.player_id.clone(),
                        site_type,
                        interaction: INTERACTION_HEAL_UNIT.into(),
                        card_id: None,
                        healing: unit_level,
                    });
                }
                PostActionEvent::ActivateUnit {
                    unit_id,
                    effect_description,
                } => {
                    result.events.push(GameEvent::UnitActivated {
                        player_id: self.player_id.clone(),
                        unit_id,
                        effect_description,
                    });
                }
                PostActionEvent::BuySpell { site_type, card_id } => {
                    result.events.push(GameEvent::SiteInteractionCompleted {
                        player_id: self.player_id.clone(),
                        site_type,
                        interaction: INTERACTION_BUY_SPELL.into(),
                        card_id: Some(card_id),
                        healing: None,
                    });
                }
                PostActionEvent::LearnAdvancedAction { site_type, card_id } => {
                    result.events.push(GameEvent::SiteInteractionCompleted {
                        player_id: self.player_id.clone(),
                        site_type,
                        interaction: INTERACTION_LEARN_ADVANCED_ACTION.into(),
                        card_id: Some(card_id),
                        healing: None,
                    });
                }
            }
        }

        let mut delta_events = Vec::new();
        let post_position = state.players[player_idx].position;
        if post_position != self.pre_position
            && !result.events.iter().any(|e| {
                matches!(
                    e,
                    GameEvent::PlayerMoved { player_id, .. } if *player_id == self.player_id
                )
            })
        {
            if let (Some(from), Some(to)) = (self.pre_position, post_position) {
                delta_events.push(GameEvent::PlayerMoved {
                    player_id: self.player_id.clone(),
                    from,
                    to,
                });
            }
        }

        // Detect combat start/end
        let post_combat = state.combat.is_some();
        if !self.pre_combat && post_combat {
            if let Some(hex) = post_position {
                let enemy_ids = state
                    .combat
                    .as_ref()
                    .map(|c| c.enemies.iter().map(|e| e.enemy_id.clone()).collect());
                delta_events.push(GameEvent::CombatStarted {
                    player_id: self.player_id.clone(),
                    hex,
                    enemy_ids,
                });
            }
        } else if self.pre_combat && !post_combat {
            // Combat ended: report the finalized outcome recorded by `end_combat`
            // (already includes any end-of-combat adjustments like Dueling, Keep halving,
            // or immediate site rewards, without re-adding pre-end_combat BowPhaseFameTracking).
            if let Some(outcome) = state.completed_combat.as_ref() {
                delta_events.push(GameEvent::CombatEnded {
                    player_id: self.player_id.clone(),
                    victory: Some(outcome.victory),
                    total_fame_gained: Some(outcome.fame_gained),
                    enemies_defeated: Some(outcome.enemies_defeated),
                });
            }
        }

        // Detect PvP combat start
        if !self.pre_pvp_combat {
            if let Some(ref pvp) = state.pvp_combat {
                delta_events.push(GameEvent::PvpCombatStarted {
                    aggressor_id: pvp.aggressor_id.clone(),
                    defender_id: pvp.defender_id.clone(),
                    hex: pvp.combat_hex_coord,
                    is_at_fortified_site: pvp.is_at_fortified_site,
                });
            }
        }

        // Detect fame gain
        let post_fame = state.players[player_idx].fame;
        if post_fame > self.pre_fame {
            delta_events.push(GameEvent::FameGained {
                player_id: self.player_id.clone(),
                amount: post_fame.abs_diff(self.pre_fame),
            });
        }

        // Detect wound gain across all players (count across all zones so drawing a wound
        // doesn't trigger). Subtract any WoundTaken already recorded (e.g. Envy wound buffered
        // in end_round so net-zero Glade heal + Envy still emits exactly once).
        for (player, &pre_wounds) in state.players.iter().zip(self.pre_wound_counts.iter()) {
            let post_wound_count = count_player_wounds(player);
            let already_emitted = state
                .event_buffer
                .iter()
                .chain(result.events.iter())
                .filter(|e| {
                    matches!(e, GameEvent::WoundTaken { player_id } if *player_id == player.id)
                })
                .count();
            let delta_count = post_wound_count
                .saturating_sub(pre_wounds)
                .saturating_sub(already_emitted);
            for _ in 0..delta_count {
                delta_events.push(GameEvent::WoundTaken {
                    player_id: player.id.clone(),
                });
            }
        }

        // Detect level up
        let post_level = state.players[player_idx].level;
        if post_level > self.pre_level {
            delta_events.push(GameEvent::LevelUp {
                player_id: self.player_id.clone(),
                new_level: post_level,
            });
        }

        // Detect enemy defeats
        if let Some(combat) = &state.combat {
            let mut running_garrison_raw = self.pre_combat_garrison_raw_fame;
            let defeated: Vec<_> = combat
                .enemies
                .iter()
                .filter(|enemy| enemy.is_defeated && !self.pre_defeated.contains(&enemy.instance_id))
                .map(|enemy| {
                    let is_garrison = enemy.is_required_for_conquest && !enemy.is_volkare();
                    let nominal = crate::combat_resolution::enemy_definition(enemy).map(|def| {
                        if enemy.is_summoned() {
                            0
                        } else {
                            let mut fame = crate::combat::combat_enemy_defeat_fame(
                                enemy,
                                def,
                                &state.scenario_config,
                                combat.fame_multiplier,
                            );
                            if let Some(ic) = combat.interactive_combat.as_ref() {
                                if enemy.instance_id == ic.target_enemy_instance_id
                                    && ic.reveal_status
                                        == mk_types::state::InteractiveCombatRevealStatus::Revealed
                                    && ic.grants_fame_bonus()
                                {
                                    fame += 1;
                                }
                            }
                            if is_garrison {
                                let (delta, next_raw) = crate::fame::garrison_fame_delta(
                                    combat.combat_context,
                                    running_garrison_raw,
                                    fame,
                                );
                                running_garrison_raw = next_raw;
                                delta
                            } else {
                                fame
                            }
                        }
                    });
                    (enemy.enemy_id.clone(), is_garrison, nominal)
                })
                .collect();
            let total_base: u32 = defeated.iter().filter_map(|(_, _, n)| *n).sum();
            let garrison_base: u32 = defeated
                .iter()
                .filter(|(_, is_garrison, _)| *is_garrison)
                .filter_map(|(_, _, n)| *n)
                .sum();
            let mut capped_budgets = crate::fame::fame_cap(state)
                .filter(|&cap| post_fame == i32::try_from(cap).unwrap_or(i32::MAX))
                .map(|_| {
                    crate::fame::split_capped_fame_non_garrison_first(
                        total_base,
                        garrison_base,
                        post_fame.saturating_sub(self.pre_fame).max(0) as u32,
                    )
                });
            for (enemy_id, is_garrison, nominal) in defeated {
                let fame = nominal.map(|nom| match capped_budgets.as_mut() {
                    Some((non_garrison_rem, garrison_rem)) => {
                        let rem = if is_garrison {
                            garrison_rem
                        } else {
                            non_garrison_rem
                        };
                        let capped = nom.min(*rem);
                        *rem -= capped;
                        capped
                    }
                    None => nom,
                });
                delta_events.push(GameEvent::EnemyDefeated {
                    player_id: self.player_id.clone(),
                    enemy_id,
                    fame_gained: fame,
                });
            }
        }

        // Detect crystal gains across all players (e.g. out-of-turn Source Opening settlement
        // crediting the skill owner on the returning player's EndTurn).
        for (player, pre) in state.players.iter().zip(self.pre_crystals.iter()) {
            let post = player.crystals;
            for (color, pre_count, post_count) in [
                (BasicManaColor::Red, pre.red, post.red),
                (BasicManaColor::Blue, pre.blue, post.blue),
                (BasicManaColor::Green, pre.green, post.green),
                (BasicManaColor::White, pre.white, post.white),
            ] {
                for _ in pre_count..post_count {
                    delta_events.push(GameEvent::CrystalGained {
                        player_id: player.id.clone(),
                        color,
                    });
                }
            }
        }

        // Detect reputation changes across all players (e.g. cooperative Necropolis
        // liberation crediting the initiator on the final invitee's action).
        for (player, &pre_reputation) in state.players.iter().zip(self.pre_reputations.iter()) {
            let post_reputation = player.reputation;
            if post_reputation != pre_reputation {
                delta_events.push(GameEvent::ReputationChanged {
                    player_id: player.id.clone(),
                    old_value: pre_reputation,
                    new_value: post_reputation,
                });
            }
        }

        roster_delta_events(
            &self.pre_units,
            &roster_snapshot(&state.players[player_idx]),
            &self.player_id,
            &mut delta_events,
        );

        // Detect skill gain
        for skill in &state.players[player_idx].skills {
            if !self.pre_skills.contains(skill) {
                delta_events.push(GameEvent::SkillGained {
                    player_id: self.player_id.clone(),
                    skill_id: skill.clone(),
                });
            }
        }

        // Detect combat phase change (unless action already emitted CombatPhaseChanged with summary)
        let post_combat_phase = state.combat.as_ref().map(|c| c.phase);
        if post_combat_phase != self.pre_combat_phase {
            if let Some(phase) = post_combat_phase {
                let already_emitted = result
                    .events
                    .iter()
                    .any(|e| matches!(e, GameEvent::CombatPhaseChanged { .. }));
                if !already_emitted {
                    delta_events.push(GameEvent::CombatPhaseChanged {
                        phase,
                        summary: None,
                    });
                }
            }
        }

        // Detect newly eliminated players before RoundEnded / GameEnded transitions.
        for (player, &was_eliminated) in state.players.iter().zip(self.pre_eliminated.iter()) {
            if !was_eliminated && player.flags.contains(PlayerFlags::ELIMINATED) {
                delta_events.push(GameEvent::PlayerEliminated {
                    player_id: player.id.clone(),
                    reason: PLAYER_ELIMINATED_REASON_PORTAL_CLOSED_DAY_1.to_string(),
                });
            }
        }

        // Detect game end
        if result.game_ended {
            delta_events.push(GameEvent::GameEnded {
                reason: crate::end_turn::game_ended_reason(state).to_string(),
                winning_player_id: state.winning_player_id.clone(),
            });
        }

        // Emit choice rewards and state deltas before any turn or round transition.
        let mut merged = self.pre_events;
        let transition_start = result
            .events
            .iter()
            .position(|event| {
                matches!(
                    event,
                    GameEvent::RoundEnded { .. }
                        | GameEvent::DarknessCheck { .. }
                        | GameEvent::TurnStarted { .. }
                )
            })
            .unwrap_or(result.events.len());
        merged.extend(result.events.drain(..transition_start));
        merged.append(&mut delta_events);
        merged.append(&mut result.events);
        result.events = merged;

        // Drain auto-resolved choice events from the effect queue event buffer
        if !state.event_buffer.is_empty() {
            result.events.append(&mut state.event_buffer);
        }

        // Fallback: if no events were generated at all, emit a generic ActionTaken
        if result.events.is_empty() {
            result.events.push(GameEvent::ActionTaken {
                player_id: self.player_id,
                action_type: action_type_label(action),
                detail: action_detail(action),
            });
        }
    }
}

fn capture_action_events(
    state: &GameState,
    player_idx: usize,
    player_id: &PlayerId,
    action: &LegalAction,
) -> (Vec<GameEvent>, Option<PostActionEvent>) {
    let mut pre_events = Vec::new();
    let mut post_event = None;

    match action {
        LegalAction::SelectTactic { tactic_id } => {
            pre_events.push(GameEvent::TacticSelected {
                player_id: player_id.clone(),
                tactic_id: tactic_id.clone(),
            });
        }
        LegalAction::RemoveTactic { .. } => {}
        LegalAction::PlayCardBasic { card_id, .. } => {
            let effect_desc = mk_data::cards::get_card(card_id.as_str())
                .and_then(|def| def.basic_effect.describe());
            pre_events.push(GameEvent::CardPlayed {
                player_id: player_id.clone(),
                card_id: card_id.clone(),
                mode: CardPlayMode::Basic,
                effect_description: effect_desc,
                mana_color: None,
            });
        }
        LegalAction::PlayCardPowered {
            card_id,
            mana_color,
            ..
        } => {
            let card_def = mk_data::cards::get_card(card_id.as_str());
            let effect_desc = card_def
                .as_ref()
                .and_then(|def| def.powered_effect.describe());
            let resolved_mana_color =
                (*mana_color).or_else(|| card_def.and_then(|def| def.powered_by.primary_color()));
            pre_events.push(GameEvent::CardPlayed {
                player_id: player_id.clone(),
                card_id: card_id.clone(),
                mode: CardPlayMode::Powered,
                effect_description: effect_desc,
                mana_color: resolved_mana_color,
            });
        }
        LegalAction::ResolveVolkareAttack { decision } => {
            pre_events.push(GameEvent::ActionTaken {
                player_id: player_id.clone(),
                action_type: action_type_label(action),
                detail: Some(crate::choice_description::volkare_attack_label(*decision).into()),
            });
        }
        LegalAction::ResolveGhostlyAttack { decision } => {
            pre_events.push(GameEvent::ActionTaken {
                player_id: player_id.clone(),
                action_type: action_type_label(action),
                detail: Some(crate::choice_description::ghostly_attack_label(*decision).into()),
            });
        }
        LegalAction::BurnMonastery => {
            pre_events.push(GameEvent::ActionTaken {
                player_id: player_id.clone(),
                action_type: action_type_label(action),
                detail: None,
            });
        }
        LegalAction::ResolveChoice { choice_index } => {
            let active = state.players[player_idx].pending.active.as_ref();
            let (source_card, source_skill) = match active {
                Some(ActivePending::Choice(pc)) => (
                    crate::public_choice_event::public_card_source(state, pc.card_id.as_ref()),
                    crate::public_choice_event::public_skill_source(state, pc.skill_id.as_ref()),
                ),
                _ => (None, None),
            };
            let chosen_desc = active.and_then(|pending| {
                crate::public_choice_event::public_choice_description(
                    pending,
                    &state.players[player_idx],
                    state,
                    player_idx,
                    *choice_index,
                )
            });
            // Scout targets are private; the room-wide event cannot expose their
            // position in the deterministic option list. Resolution uses the real index.
            let public_index = match active {
                Some(ActivePending::UnitAbilityChoice { options, .. })
                    if matches!(
                        options.get(*choice_index),
                        Some(
                            UnitAbilityChoiceOption::ScoutPeekHex { .. }
                                | UnitAbilityChoiceOption::ScoutPeekPile { .. }
                        )
                    ) =>
                {
                    0
                }
                _ => *choice_index,
            };
            pre_events.push(GameEvent::ChoiceResolved {
                player_id: player_id.clone(),
                choice_index: public_index,
                card_id: source_card,
                skill_id: source_skill,
                chosen_description: chosen_desc,
            });
        }
        LegalAction::EnterSite => {
            if let Some(hex) = state.players[player_idx].position {
                let site_type = player_site_type(state, player_idx);
                pre_events.push(GameEvent::SiteEntered {
                    player_id: player_id.clone(),
                    hex,
                    site_type,
                });
            }
        }
        LegalAction::InteractSite { healing } => {
            if let Some(site_type) = player_site_type(state, player_idx) {
                post_event = Some(PostActionEvent::InteractSite {
                    site_type,
                    healing: *healing,
                });
            }
        }
        LegalAction::HealUnitAtSite { unit_instance_id } => {
            if let Some(site_type) = player_site_type(state, player_idx) {
                let unit_level = state.players[player_idx]
                    .units
                    .iter()
                    .find(|u| u.instance_id == *unit_instance_id)
                    .map(|u| u.level as u32);
                post_event = Some(PostActionEvent::HealUnitAtSite {
                    site_type,
                    unit_level,
                });
            }
        }
        LegalAction::ActivateUnit {
            unit_instance_id,
            ability_index,
        } => {
            let unit_info = state.players[player_idx]
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
                .map(|u| u.unit_id.clone());
            if let Some(unit_id) = unit_info {
                let effect_description = mk_data::units::get_unit(unit_id.as_str())
                    .and_then(|def| def.abilities.get(*ability_index))
                    .map(|slot| slot.ability.describe());
                post_event = Some(PostActionEvent::ActivateUnit {
                    unit_id,
                    effect_description,
                });
            }
        }
        LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id } => {
            pre_events.push(GameEvent::CardGained {
                player_id: player_id.clone(),
                card_id: advanced_action_id.clone(),
            });
        }
        LegalAction::AnnounceEndOfRound => {
            pre_events.push(GameEvent::ActionTaken {
                player_id: player_id.clone(),
                action_type: action_type_label(action),
                detail: None,
            });
            pre_events.push(GameEvent::TurnEnded {
                player_id: player_id.clone(),
            });
        }
        LegalAction::EndTurn | LegalAction::ForfeitTurn => {
            pre_events.push(GameEvent::TurnEnded {
                player_id: player_id.clone(),
            });
        }
        LegalAction::DeclareRest => {
            pre_events.push(GameEvent::Rested {
                player_id: player_id.clone(),
            });
        }
        LegalAction::CompleteRest { .. } => {
            pre_events.push(GameEvent::RestCompleted {
                player_id: player_id.clone(),
            });
        }
        LegalAction::UseSkill { skill_id } => {
            let effect_desc = mk_data::skills::get_skill_description(skill_id.as_str());
            pre_events.push(GameEvent::SkillUsed {
                player_id: player_id.clone(),
                skill_id: skill_id.clone(),
                effect_description: effect_desc,
            });
        }
        LegalAction::ReturnInteractiveSkill { skill_id } => {
            pre_events.push(GameEvent::InteractiveSkillReturned {
                player_id: player_id.clone(),
                skill_id: skill_id.clone(),
            });
        }
        LegalAction::SubsetSelect { .. }
            if state.players[player_idx].pending.active.is_none() =>
        {
            post_event = Some(PostActionEvent::SubsetSelectFirst);
        }
        LegalAction::SubsetConfirm => {
            if let Some(ActivePending::SubsetSelection(ss)) =
                &state.players[player_idx].pending.active
            {
                pre_events.push(GameEvent::SubsetSelectionConfirmed {
                    player_id: player_id.clone(),
                    kind: crate::client_state::subset_selection_kind_label(&ss.kind).to_string(),
                    count: ss.selected.len(),
                });
            }
        }
        LegalAction::BuySpell { card_id, .. } => {
            let site_type = player_site_type(state, player_idx).unwrap_or(SiteType::Monastery);
            post_event = Some(PostActionEvent::BuySpell {
                site_type,
                card_id: card_id.clone(),
            });
        }
        LegalAction::LearnAdvancedAction { card_id, .. } => {
            let site_type = player_site_type(state, player_idx).unwrap_or(SiteType::Monastery);
            post_event = Some(PostActionEvent::LearnAdvancedAction {
                site_type,
                card_id: card_id.clone(),
            });
        }
        LegalAction::SelectReward { card_id, .. } => {
            pre_events.push(GameEvent::RewardSelected {
                player_id: player_id.clone(),
                card_id: card_id.clone(),
            });
        }
        _ => {}
    }

    (pre_events, post_event)
}

/// Unit roster entry captured around an action for event synthesis.
///
/// Keyed by `UnitInstanceId` because two units can share a printed `UnitId`
/// (e.g. two Peasants); the emitted events keep the printed `UnitId` payload.
struct RosterEntry {
    instance_id: UnitInstanceId,
    unit_id: UnitId,
    wounded: bool,
}

fn roster_snapshot(player: &PlayerState) -> Vec<RosterEntry> {
    player
        .units
        .iter()
        .map(|u| RosterEntry {
            instance_id: u.instance_id.clone(),
            unit_id: u.unit_id.clone(),
            wounded: u.wounded,
        })
        .collect()
}

/// Emit recruit, destroy, and wound events by comparing unit instances.
///
/// Order is preserved from the previous implementation: recruits (post-roster
/// order), then destructions (pre-roster order), then new wounds (post-roster order).
fn roster_delta_events(
    pre: &[RosterEntry],
    post: &[RosterEntry],
    player_id: &PlayerId,
    out: &mut Vec<GameEvent>,
) {
    let find = |roster: &[RosterEntry], id: &UnitInstanceId| -> Option<bool> {
        roster.iter().find(|e| e.instance_id == *id).map(|e| e.wounded)
    };

    for unit in post {
        if find(pre, &unit.instance_id).is_none() {
            out.push(GameEvent::UnitRecruited {
                player_id: player_id.clone(),
                unit_id: unit.unit_id.clone(),
            });
        }
    }

    for unit in pre {
        if find(post, &unit.instance_id).is_none() {
            out.push(GameEvent::UnitDestroyed {
                player_id: player_id.clone(),
                unit_id: unit.unit_id.clone(),
            });
        }
    }

    for unit in post {
        if unit.wounded && find(pre, &unit.instance_id) == Some(false) {
            out.push(GameEvent::UnitWounded {
                player_id: player_id.clone(),
                unit_id: unit.unit_id.clone(),
            });
        }
    }
}

/// Derive a human-readable label for a LegalAction variant (compile-time exhaustive).
fn action_type_label(action: &LegalAction) -> String {
    match action {
        LegalAction::SelectTactic { .. } => "SelectTactic".to_string(),
        LegalAction::RemoveTactic { .. } => "RemoveTactic".to_string(),
        LegalAction::PlayCardBasic { .. } => "PlayCardBasic".to_string(),
        LegalAction::PlayCardPowered { .. } => "PlayCardPowered".to_string(),
        LegalAction::PlayCardSideways { .. } => "PlayCardSideways".to_string(),
        LegalAction::Move { .. } => "Move".to_string(),
        LegalAction::Explore { .. } => "Explore".to_string(),
        LegalAction::ChallengeRampaging { .. } => "ChallengeRampaging".to_string(),
        LegalAction::AddRampagingHex { .. } => "AddRampagingHex".to_string(),
        LegalAction::ConfirmRampagingChallenge => "ConfirmRampagingChallenge".to_string(),
        LegalAction::DeclareBlock { .. } => "DeclareBlock".to_string(),
        LegalAction::ResolveChoice { .. } => "ResolveChoice".to_string(),
        LegalAction::ResolveDiscardForBonus { .. } => "ResolveDiscardForBonus".to_string(),
        LegalAction::ResolveDecompose { .. } => "ResolveDecompose".to_string(),
        LegalAction::SpendMoveOnCumbersome { .. } => "SpendMoveOnCumbersome".to_string(),
        LegalAction::ResolveTacticDecision { data } => match data {
            TacticDecisionData::SparingPowerStash => "SparingPowerStash".to_string(),
            TacticDecisionData::SparingPowerTake => "SparingPowerTake".to_string(),
            TacticDecisionData::Preparation { .. } => "PreparationSelect".to_string(),
            TacticDecisionData::ManaSteal { .. } => "ManaSteal".to_string(),
            TacticDecisionData::LongNightActivate => "LongNightActivate".to_string(),
            TacticDecisionData::LongNightSkip => "LongNightSkip".to_string(),
        },
        LegalAction::ActivateTactic => "ActivateTactic".to_string(),
        LegalAction::InitiateManaSearch => "InitiateManaSearch".to_string(),
        LegalAction::BeginInteraction => "BeginInteraction".to_string(),
        LegalAction::BeginPeacefulMomentHealing => "BeginPeacefulMomentHealing".to_string(),
        LegalAction::EnterSite => "EnterSite".to_string(),
        LegalAction::EnterMazePath { .. } => "EnterMazePath".to_string(),
        LegalAction::AbandonMazeEntry => "AbandonMazeEntry".to_string(),
        LegalAction::InteractSite { .. } => "InteractSite".to_string(),
        LegalAction::HealUnitAtSite { .. } => "HealUnitAtSite".to_string(),
        LegalAction::SpendHealingOnHero => "SpendHealingOnHero".to_string(),
        LegalAction::SpendHealingOnUnit { .. } => "SpendHealingOnUnit".to_string(),
        LegalAction::PlunderSite => "PlunderSite".to_string(),
        LegalAction::SkipFreeExplore => "SkipFreeExplore".to_string(),
        LegalAction::ResolveVolkareAttack { .. } => "ResolveVolkareAttack".to_string(),
        LegalAction::ResolveGhostlyAttack { .. } => "ResolveGhostlyAttack".to_string(),
        LegalAction::DeclinePlunder => "DeclinePlunder".to_string(),
        LegalAction::ResolveGladeWound { .. } => "ResolveGladeWound".to_string(),
        LegalAction::RecruitUnit { .. } => "RecruitUnit".to_string(),
        LegalAction::ActivateUnit { .. } => "ActivateUnit".to_string(),
        LegalAction::AssignDamageToHero { .. } => "AssignDamageToHero".to_string(),
        LegalAction::AssignDamageToUnit { .. } => "AssignDamageToUnit".to_string(),
        LegalAction::ChooseLevelUpSkill { .. } => "ChooseLevelUpSkill".to_string(),
        LegalAction::ChooseLevelUpAdvancedAction { .. } => "ChooseLevelUpAdvancedAction".to_string(),
        LegalAction::EndTurn => "EndTurn".to_string(),
        LegalAction::DeclareRest => "DeclareRest".to_string(),
        LegalAction::CompleteRest { .. } => "CompleteRest".to_string(),
        LegalAction::ResolveAttack => "ResolveAttack".to_string(),
        LegalAction::EndCombatPhase => "EndCombatPhase".to_string(),
        LegalAction::UseSkill { .. } => "UseSkill".to_string(),
        LegalAction::RotateMasterOfChaosFree => "RotateMasterOfChaosFree".to_string(),
        LegalAction::ReturnInteractiveSkill { .. } => "ReturnInteractiveSkill".to_string(),
        LegalAction::FlipSkillBack { .. } => "FlipSkillBack".to_string(),
        LegalAction::SubsetSelect { .. } => "SubsetSelect".to_string(),
        LegalAction::SubsetConfirm => "SubsetConfirm".to_string(),
        LegalAction::AnnounceEndOfRound => "AnnounceEndOfRound".to_string(),
        LegalAction::ForfeitTurn => "ForfeitTurn".to_string(),
        LegalAction::UseFactionToken { .. } => "UseFactionToken".to_string(),
        LegalAction::DiscardFactionTokenForBonus { .. } => {
            "DiscardFactionTokenForBonus".to_string()
        }
        LegalAction::Undo => "Undo".to_string(),
        LegalAction::BuyArtifact => "BuyArtifact".to_string(),
        LegalAction::BuyCityAdvancedAction { .. } => "BuyCityAdvancedAction".to_string(),
        LegalAction::BuyCityAdvancedActionFromDeck => "BuyCityAdvancedActionFromDeck".to_string(),
        LegalAction::BuyLearningAdvancedAction { .. } => "BuyLearningAdvancedAction".to_string(),
        LegalAction::AddEliteToOffer => "AddEliteToOffer".to_string(),
        LegalAction::AddRegularUnitToOffer => "AddRegularUnitToOffer".to_string(),
        LegalAction::PursueStragglers { .. } => "PursueStragglers".to_string(),
        LegalAction::SelectArtifact { .. } => "SelectArtifact".to_string(),
        LegalAction::BuySpell { .. } => "BuySpell".to_string(),
        LegalAction::LearnAdvancedAction { .. } => "LearnAdvancedAction".to_string(),
        LegalAction::BurnMonastery => ACTION_TYPE_BURN_MONASTERY.to_string(),
        LegalAction::ActivateMagicalGlade { .. } => "ActivateMagicalGlade".to_string(),
        LegalAction::PerformIncantation => "PerformIncantation".to_string(),
        LegalAction::SelectReward { .. } => "SelectReward".to_string(),
        LegalAction::AltarTribute { .. } => "AltarTribute".to_string(),
        LegalAction::SealGraveyard { .. } => "SealGraveyard".to_string(),
        LegalAction::AssignBanner { .. } => "AssignBanner".to_string(),
        LegalAction::UseBannerCourage { .. } => "UseBannerCourage".to_string(),
        LegalAction::UseBannerFear { .. } => "UseBannerFear".to_string(),
        LegalAction::ConvertMoveToAttack { .. } => "ConvertMoveToAttack".to_string(),
        LegalAction::ConvertInfluenceToBlock { .. } => "ConvertInfluenceToBlock".to_string(),
        LegalAction::ApplyBlockBoost { .. } => "ApplyBlockBoost".to_string(),
        LegalAction::PayHeroesAssaultInfluence => "PayHeroesAssaultInfluence".to_string(),
        LegalAction::PayThugsDamageInfluence { .. } => "PayThugsDamageInfluence".to_string(),
        LegalAction::ResolveUnitMaintenance { .. } => "ResolveUnitMaintenance".to_string(),
        LegalAction::EndMovement => "EndMovement".to_string(),
        LegalAction::ResolvePursuitMove { .. } => "ResolvePursuitMove".to_string(),
        LegalAction::UndergroundTravel { .. } => "UndergroundTravel".to_string(),
        LegalAction::SelectSecretSiteHex { .. } => "SelectSecretSiteHex".to_string(),
        LegalAction::ResolveControlOverOffers { .. } => "ResolveControlOverOffers".to_string(),
        LegalAction::ResolveHigherLevelDraft { .. } => "ResolveHigherLevelDraft".to_string(),
        LegalAction::ResolveActionUpgrades { .. } => "ResolveActionUpgrades".to_string(),
        LegalAction::ResolveHexCostReduction { .. } => "ResolveHexCostReduction".to_string(),
        LegalAction::ResolveTerrainCostReduction { .. } => "ResolveTerrainCostReduction".to_string(),
        LegalAction::ResolveCrystalRollColor { .. } => "ResolveCrystalRollColor".to_string(),
        LegalAction::ForfeitUnitReward => "ForfeitUnitReward".to_string(),
        LegalAction::DisbandUnitForReward { .. } => "DisbandUnitForReward".to_string(),
        LegalAction::ResolveSourceOpeningReroll { .. } => "ResolveSourceOpeningReroll".to_string(),
        LegalAction::ResolveTraining { .. } => "ResolveTraining".to_string(),
        LegalAction::ResolveBookOfWisdom { .. } => "ResolveBookOfWisdom".to_string(),
        LegalAction::ResolveTomeOfAllSpells { .. } => "ResolveTomeOfAllSpells".to_string(),
        LegalAction::ResolveCircletOfProficiency { .. } => "ResolveCircletOfProficiency".to_string(),
        LegalAction::ResolveMaximalEffect { .. } => "ResolveMaximalEffect".to_string(),
        LegalAction::ResolveMeditation { .. } => "ResolveMeditation".to_string(),
        LegalAction::MeditationDoneSelecting => "MeditationDoneSelecting".to_string(),
        LegalAction::ResolveBannerProtection { .. } => "ResolveBannerProtection".to_string(),
        LegalAction::ResolveCardEndTurnEffect { .. } => "ResolveCardEndTurnEffect".to_string(),
        LegalAction::ProposeCooperativeAssault { .. } => "ProposeCooperativeAssault".to_string(),
        LegalAction::RespondToCooperativeProposal { .. } => {
            "RespondToCooperativeProposal".to_string()
        }
        LegalAction::CancelCooperativeProposal => "CancelCooperativeProposal".to_string(),
        LegalAction::ProposeVolkareCoop { .. } => "ProposeVolkareCoop".to_string(),
        LegalAction::RespondToVolkareCoop { .. } => "RespondToVolkareCoop".to_string(),
        LegalAction::CancelVolkareCoop => "CancelVolkareCoop".to_string(),
        LegalAction::DeclineVolkareCoopDefense => "DeclineVolkareCoopDefense".to_string(),
        LegalAction::InitiatePvp { .. } => "InitiatePvp".to_string(),
        LegalAction::ChoosePvpAttendance { .. } => "ChoosePvpAttendance".to_string(),
        LegalAction::AssignPvpDamageToHero => "AssignPvpDamageToHero".to_string(),
        LegalAction::AssignPvpDamageToUnit { .. } => "AssignPvpDamageToUnit".to_string(),
        LegalAction::StealPvpArtifact { .. } => "StealPvpArtifact".to_string(),
        LegalAction::ForcePvpRetreat { .. } => "ForcePvpRetreat".to_string(),
        LegalAction::RemoveMagicalSeal { .. } => "RemoveMagicalSeal".to_string(),
        LegalAction::ResolvePityWound { .. } => "ResolvePityWound".to_string(),
        LegalAction::ResolveInitialAaDraft { .. } => "ResolveInitialAaDraft".to_string(),
        LegalAction::ResolveDraftedAaInsert { .. } => "ResolveDraftedAaInsert".to_string(),
        LegalAction::PickAuctionHero { .. } => "PickAuctionHero".to_string(),
        LegalAction::BidHeroAuction { .. } => "BidHeroAuction".to_string(),
        LegalAction::PassHeroAuction => "PassHeroAuction".to_string(),
        LegalAction::SelectInteractiveCombatColor { .. } => {
            "SelectInteractiveCombatColor".to_string()
        }
    }
}

/// Derive a human-readable detail string for a LegalAction variant.
///
/// Returns `None` when the action type label is self-explanatory.
fn action_detail(action: &LegalAction) -> Option<String> {
    match action {
        LegalAction::ResolveTerrainCostReduction { terrain } => Some(format!("{terrain:?}")),
        LegalAction::ResolvePursuitMove { target } => {
            Some(format!("hex ({}, {})", target.q, target.r))
        }
        LegalAction::UndergroundTravel { target, cost } => {
            Some(format!("hex ({}, {}) cost {cost}", target.q, target.r))
        }
        LegalAction::SelectSecretSiteHex { coord } => {
            Some(format!("hex ({}, {})", coord.q, coord.r))
        }
        LegalAction::ResolveHigherLevelDraft { action } => Some(match action {
            mk_types::legal_action::HigherLevelDraftAction::ClaimFreeAdvancedAction { index } => {
                format!("claim free AA #{index}")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyAdvancedAction { index } => {
                format!("buy AA #{index}")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyUnit { index } => {
                format!("buy unit #{index}")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuySpell { index, use_crystal } => {
                if *use_crystal {
                    format!("buy spell #{index} (crystal discount)")
                } else {
                    format!("buy spell #{index}")
                }
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyArtifact { index } => {
                format!("buy artifact #{index}")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyCrystal { color } => {
                format!("buy {color:?} crystal")
            }
            mk_types::legal_action::HigherLevelDraftAction::Finish => "finish draft".to_string(),
        }),
        LegalAction::ResolveActionUpgrades { action } => Some(match action {
            mk_types::legal_action::ActionUpgradesAction::PickAdvancedAction { aa_index } => {
                format!("pick AA #{aa_index}")
            }
            mk_types::legal_action::ActionUpgradesAction::ThrowAwayCard { card_index } => {
                format!("throw away card #{card_index}")
            }
            mk_types::legal_action::ActionUpgradesAction::Skip => "skip".to_string(),
        }),
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa,
            remove_middle_spell,
        } => Some(match (*remove_middle_aa, *remove_middle_spell) {
            (false, false) => "bottom cards only".to_string(),
            (true, false) => "also remove middle AA".to_string(),
            (false, true) => "also remove middle Spell".to_string(),
            (true, true) => "also remove middle AA and Spell".to_string(),
        }),
        LegalAction::ResolveHexCostReduction { coordinate } => {
            Some(format!("hex ({}, {})", coordinate.q, coordinate.r))
        }
        LegalAction::AddRampagingHex { hex } => Some(format!("hex ({}, {})", hex.q, hex.r)),
        LegalAction::ConvertMoveToAttack {
            move_points,
            attack_type,
        } => Some(format!("{move_points} move → {attack_type:?}")),
        LegalAction::ConvertInfluenceToBlock {
            influence_points,
            element,
        } => {
            let elem = element.map_or("Physical".to_string(), |e| format!("{e:?}"));
            Some(format!("{influence_points} influence → {elem} Block"))
        }
        LegalAction::ApplyBlockBoost { element } => Some(format!("{element:?}")),
        LegalAction::SpendMoveOnCumbersome { enemy_instance_id } => {
            Some(format!("{enemy_instance_id}"))
        }
        LegalAction::DeclareBlock {
            enemy_instance_id, ..
        } => Some(format!("{enemy_instance_id}")),
        LegalAction::AssignDamageToHero { .. } => Some("to hero".to_string()),
        LegalAction::AssignDamageToUnit {
            unit_instance_id, ..
        } => Some(format!("to {unit_instance_id}")),
        LegalAction::AssignPvpDamageToHero => Some("to rival hero".to_string()),
        LegalAction::AssignPvpDamageToUnit { unit_instance_id } => {
            Some(format!("to rival unit {unit_instance_id}"))
        }
        LegalAction::StealPvpArtifact {
            card_id, location, ..
        } => Some(format!("{card_id} from {location:?}")),
        LegalAction::ForcePvpRetreat { destination, cost } => {
            Some(format!("to ({}, {}) cost {cost}", destination.q, destination.r))
        }
        LegalAction::RemoveMagicalSeal { row, mana_color } => {
            Some(format!("row {row} with {mana_color:?}"))
        }
        LegalAction::ResolvePityWound { remove_wound } => Some(if *remove_wound {
            "remove wound".to_string()
        } else {
            "keep wounds".to_string()
        }),
        LegalAction::PickAuctionHero { hero } => Some(format!("{hero:?}")),
        LegalAction::BidHeroAuction { fame } => Some(format!("{fame} fame")),
        LegalAction::PassHeroAuction => None,
        LegalAction::SelectInteractiveCombatColor { .. } => None,
        LegalAction::ResolveBannerProtection { remove_all } => Some(if *remove_all {
            "remove wounds".to_string()
        } else {
            "keep wounds".to_string()
        }),
        LegalAction::ResolveSourceOpeningReroll { reroll } => Some(if *reroll {
            "reroll".to_string()
        } else {
            "keep".to_string()
        }),
        LegalAction::ResolveCardEndTurnEffect { decision } => Some(match decision {
            CardEndTurnDecision::Accept => "place on deck".to_string(),
            CardEndTurnDecision::Skip => "skip".to_string(),
            CardEndTurnDecision::SelectDiscard { discard_index } => {
                format!("discard hand card {discard_index:?} to reclaim Crystal Joy")
            }
        }),
        LegalAction::ResolveCrystalRollColor { color } => Some(format!("{color:?}")),
        LegalAction::EnterMazePath { path } => Some(format!("{path:?} ({})", path.move_cost())),
        LegalAction::ResolveGladeWound { choice } => Some(format!("{choice:?}")),
        LegalAction::Move { target, cost } => {
            Some(format!("to ({}, {}) cost {cost}", target.q, target.r))
        }
        LegalAction::Explore { target_center } => {
            Some(format!("toward ({}, {})", target_center.q, target_center.r))
        }
        LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::ManaSteal { die_index },
        } => Some(format!("die #{die_index}")),
        LegalAction::ResolveTacticDecision { .. } => None,
        LegalAction::PayThugsDamageInfluence { unit_instance_id } => {
            Some(format!("{unit_instance_id}"))
        }
        LegalAction::SelectArtifact { card_id } => Some(format!("{card_id}")),
        LegalAction::AltarTribute { mana_sources } => {
            Some(format!("{} mana", mana_sources.len()))
        }
        LegalAction::SealGraveyard { mana_source } => {
            Some(format!("{:?} {:?}", mana_source.color, mana_source.source_type))
        }
        LegalAction::UseFactionToken { token_id } => Some(token_id.to_string()),
        LegalAction::DiscardFactionTokenForBonus { token_id, bonus } => {
            Some(format!("{token_id} ({bonus:?})"))
        }
        _ => None,
    }
}

/// Generate the initial batch of events for a newly created game.
///
/// Called once after `create_solo_game()` + `place_initial_tiles()` to produce
/// the first set of events (GameStarted, TurnStarted) that go into the first
/// replay frame.
pub fn initial_events(state: &GameState, seed: u32, hero: Hero) -> Vec<GameEvent> {
    let mut events = Vec::new();
    events.push(GameEvent::GameStarted { seed, hero });
    if let Some(player) = state.players.first() {
        events.push(GameEvent::TurnStarted {
            player_id: player.id.clone(),
            round: state.round,
            time_of_day: state.time_of_day,
        });
    }
    events
}
