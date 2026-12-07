//! Execution pipeline — `apply_legal_action()` dispatch.
//!
//! Takes a `LegalAction` and applies it to the game state, returning an
//! `ApplyResult` on success or `ApplyError` on failure. Every action from
//! `enumerate_legal_actions()` MUST succeed — the contract is CI-gated.

use mk_types::enums::*;
use mk_types::events::{CardPlayMode, GameEvent};
use mk_types::ids::{CombatInstanceId, PlayerId, SkillId, UnitId, UnitInstanceId};
use mk_types::legal_action::{CardEndTurnDecision, LegalAction, TacticDecisionData};
use mk_types::state::*;

use crate::undo::UndoStack;

mod choices;
mod combat_actions;
mod combat_end;
mod conversions;
mod sites;
mod skills;
mod skills_complex;
mod skills_interactive;
mod tactics;
mod turn_flow;
mod units;

// Public re-exports (used outside this crate or as the module's public API)
pub use crate::modifiers::{
    expire_modifiers_round_end, expire_modifiers_turn_end, expire_modifiers_turn_start,
};
pub use sites::try_negate_wound_with_fortitude;
pub use units::apply_select_enemy_effects_pub;
pub(crate) use units::apply_attack_with_modifiers;
pub use skills::{
    apply_power_of_pain_pub, apply_i_dont_give_a_damn_pub,
    apply_who_needs_magic_pub, apply_universal_power_pub,
    push_passive_skill_modifiers,
};
pub use skills_interactive::place_skill_in_center_pub;

// Crate-internal re-exports (used by other modules within this crate)
pub(crate) use conversions::{effective_influence_to_block_cost, effective_move_to_attack_cost};
pub(crate) use skills::push_universal_power_modifiers;
pub(crate) use skills_complex::{
    has_shapeshift_eligible_cards, know_your_prey_targets,
    has_polarization_options,
    apply_dueling_target_pub,
    execute_invocation, execute_polarization,
    setup_curse_mode, execute_curse_mode, execute_curse_attack_index,
    execute_forked_lightning_target,
    setup_know_your_prey_options, execute_know_your_prey_option,
    execute_puppet_master_select_token, execute_puppet_master_use_mode,
    execute_shapeshift_card_select, execute_shapeshift_type_select,
    execute_regenerate,
};
pub(crate) use skills_interactive::{
    execute_ritual_of_pain_discard, execute_natures_vengeance_target,
    execute_mana_overload_color_select, execute_source_opening_die_select,
};

// =============================================================================
// Error & result types
// =============================================================================

/// Error from applying a legal action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// The action set was computed at a different epoch than the current state.
    StaleActionSet { expected: u64, got: u64 },
    /// Internal error — should never happen for properly enumerated actions.
    InternalError(String),
}

/// Result of applying a legal action.
#[derive(Debug, Clone)]
pub struct ApplyResult {
    /// Whether the caller should re-enumerate legal actions.
    pub needs_reenumeration: bool,
    /// Whether the game has ended.
    pub game_ended: bool,
    /// Events emitted by this action (for replay recording / activity feed).
    pub events: Vec<GameEvent>,
}

// =============================================================================
// Public API
// =============================================================================

/// Apply a legal action to the game state.
///
/// # Epoch check
/// The `expected_epoch` must match `state.action_epoch`. If they differ,
/// the action set is stale and the caller must re-enumerate.
///
/// # Contract
/// For every action produced by `enumerate_legal_actions()`, this function
/// MUST return `Ok(...)`. A failure is a contract violation (CI-gated test).
pub fn apply_legal_action(
    state: &mut GameState,
    undo_stack: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
    expected_epoch: u64,
) -> Result<ApplyResult, ApplyError> {
    // Epoch check
    if state.action_epoch != expected_epoch {
        return Err(ApplyError::StaleActionSet {
            expected: state.action_epoch,
            got: expected_epoch,
        });
    }

    // Capture pre-action state for event generation and cross-player undo boundary checks
    let is_cross_player_action = !crate::legal_actions::is_active_player(state, player_idx);
    let player_id = state.players[player_idx].id.clone();
    let pre_position = state.players[player_idx].position;
    let pre_fame = state.players[player_idx].fame;
    let pre_combat = state.combat.is_some();
    let pre_level = state.players[player_idx].level;
    let pre_wound_count = {
        let p = &state.players[player_idx];
        p.hand.iter().chain(p.deck.iter()).chain(p.discard.iter()).chain(p.play_area.iter())
            .filter(|c| c.as_str() == "wound")
            .count()
    };
    let pre_crystals = state.players[player_idx].crystals;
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
    let pre_reputation = state.players[player_idx].reputation;
    let pre_units = roster_snapshot(&state.players[player_idx]);
    let pre_skills: Vec<SkillId> = state.players[player_idx].skills.clone();
    let pre_combat_phase = state.combat.as_ref().map(|c| c.phase);
    let mut events = Vec::new();

    let mut result = match action {
        LegalAction::SelectTactic { tactic_id } => {
            // Irreversible: set checkpoint
            undo_stack.set_checkpoint();
            events.push(GameEvent::TacticSelected {
                player_id: player_id.clone(),
                tactic_id: tactic_id.clone(),
            });
            tactics::apply_select_tactic(state, player_idx, tactic_id)?
        }

        LegalAction::PlayCardBasic { hand_index, card_id } => {
            let effect_desc = mk_data::cards::get_card(card_id.as_str())
                .and_then(|def| def.basic_effect.describe());
            events.push(GameEvent::CardPlayed {
                player_id: player_id.clone(),
                card_id: card_id.clone(),
                mode: CardPlayMode::Basic,
                effect_description: effect_desc,
                mana_color: None,
            });
            turn_flow::apply_play_card(state, player_idx, *hand_index, false, None, undo_stack)?
        }

        LegalAction::PlayCardPowered {
            hand_index,
            card_id,
            mana_color,
        } => {
            let card_def = mk_data::cards::get_card(card_id.as_str());
            let effect_desc = card_def
                .as_ref()
                .and_then(|def| def.powered_effect.describe());
            let resolved_mana_color =
                (*mana_color).or_else(|| card_def.and_then(|def| def.powered_by.primary_color()));
            events.push(GameEvent::CardPlayed {
                player_id: player_id.clone(),
                card_id: card_id.clone(),
                mode: CardPlayMode::Powered,
                effect_description: effect_desc,
                mana_color: resolved_mana_color,
            });
            turn_flow::apply_play_card(state, player_idx, *hand_index, true, *mana_color, undo_stack)?
        }

        LegalAction::PlayCardSideways {
            hand_index,
            card_id: _,
            sideways_as,
        } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            turn_flow::apply_play_card_sideways(state, player_idx, *hand_index, *sideways_as)?
        }

        LegalAction::Move { target, .. } => {
            // Reversible unless hidden info is revealed or RNG is consumed
            undo_stack.save(state);
            turn_flow::apply_move(state, player_idx, *target, undo_stack)?
        }

        LegalAction::Explore { target_center } => {
            // Irreversible: set checkpoint (tile reveal + RNG)
            undo_stack.set_checkpoint();
            turn_flow::apply_explore(state, player_idx, *target_center)?
        }

        LegalAction::ChallengeRampaging { hex } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            turn_flow::apply_challenge_rampaging(state, player_idx, *hex)?
        }

        LegalAction::DeclareBlock {
            enemy_instance_id,
            attack_index,
        } => {
            // Irreversible: set checkpoint
            undo_stack.set_checkpoint();
            combat_actions::apply_declare_block(state, player_idx, enemy_instance_id, *attack_index)?
        }

        LegalAction::ResolveChoice { choice_index } => {
            // Reversible for the active player; cross-player resolutions (e.g., out-of-turn
            // interactive skill returns) must not be rolled back by the active player's Undo.
            if is_cross_player_action {
                undo_stack.set_checkpoint();
            } else {
                undo_stack.save(state);
            }
            // Extract source context from the pending choice before it's consumed
            let (source_card, source_skill, chosen_desc) = match &state.players[player_idx].pending.active {
                Some(mk_types::pending::ActivePending::Choice(pc)) => {
                    let desc = pc.options.get(*choice_index).and_then(|e| e.describe())
                        .or_else(|| describe_choice_resolution(&pc.resolution, *choice_index, state, player_idx));
                    (pc.card_id.clone(), pc.skill_id.clone(), desc)
                }
                Some(mk_types::pending::ActivePending::UnitAbilityChoice { options, .. }) => {
                    let desc = options.get(*choice_index)
                        .map(units::describe_unit_choice);
                    (None, None, desc)
                }
                Some(mk_types::pending::ActivePending::SelectCombatEnemy { eligible_enemy_ids, .. }) => {
                    let desc = eligible_enemy_ids.get(*choice_index).map(|eid| {
                        // Resolve instance ID to enemy name via combat state
                        let enemy_name = state.combat.as_ref()
                            .and_then(|c| c.enemies.iter().find(|e| e.instance_id.as_str() == eid.as_str()))
                            .and_then(|e| mk_data::enemies::get_enemy(e.enemy_id.as_str()))
                            .map(|def| def.name)
                            .unwrap_or(eid.as_str());
                        format!("Target {}", enemy_name)
                    });
                    (None, None, desc)
                }
                _ => (None, None, None),
            };
            events.push(GameEvent::ChoiceResolved {
                player_id: player_id.clone(),
                choice_index: *choice_index,
                card_id: source_card,
                skill_id: source_skill,
                chosen_description: chosen_desc,
            });
            choices::apply_resolve_choice(state, player_idx, *choice_index, undo_stack)?
        }

        LegalAction::ResolveDiscardForBonus {
            choice_index,
            discard_count,
        } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            choices::apply_resolve_discard_for_bonus(state, player_idx, *choice_index, *discard_count, undo_stack)?
        }

        LegalAction::ResolveDecompose { hand_index } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            choices::apply_resolve_decompose(state, player_idx, *hand_index, undo_stack)?
        }

        LegalAction::SpendMoveOnCumbersome {
            enemy_instance_id,
        } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            combat_actions::apply_spend_move_on_cumbersome(state, player_idx, enemy_instance_id)?
        }

        LegalAction::ResolveTacticDecision { data } => {
            // Irreversible: uses RNG for shuffles
            undo_stack.set_checkpoint();
            tactics::apply_resolve_tactic_decision(state, player_idx, data)?
        }

        LegalAction::ActivateTactic => {
            // Irreversible: changes game state significantly
            undo_stack.set_checkpoint();
            tactics::apply_activate_tactic(state, player_idx)?
        }

        LegalAction::InitiateManaSearch => {
            // Reversible: save snapshot (enters SubsetSelection, undo returns to normal turn)
            undo_stack.save(state);
            tactics::apply_initiate_mana_search(state, player_idx)?
        }

        LegalAction::BeginInteraction => {
            // Reversible: commits the action and enters the interaction window.
            undo_stack.save(state);
            let site_type = state.players[player_idx].position
                .and_then(|hex| state.map.hexes.get(&hex.key()))
                .and_then(|h| h.site.as_ref())
                .map(|s| s.site_type);
            state.players[player_idx].flags.insert(PlayerFlags::IS_INTERACTING);
            state.players[player_idx]
                .flags
                .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
            ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: if let Some(st) = site_type {
                    vec![GameEvent::SiteInteractionStarted {
                        player_id: player_id.clone(),
                        site_type: st,
                    }]
                } else {
                    Vec::new()
                },
            }
        }

        LegalAction::BeginPeacefulMomentHealing => {
            // Reversible: clears flags, enters conversion pending.
            undo_stack.save(state);
            crate::effect_queue::enter_peaceful_moment_conversion_with_undo(
                state,
                player_idx,
                Some(undo_stack),
            );
            ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            }
        }

        LegalAction::EnterSite => {
            // Irreversible: draws enemy tokens (RNG)
            undo_stack.set_checkpoint();
            if let Some(hex) = state.players[player_idx].position {
                let site_type = state.map.hexes.get(&hex.key())
                    .and_then(|h| h.site.as_ref())
                    .map(|s| s.site_type);
                events.push(GameEvent::SiteEntered {
                    player_id: player_id.clone(),
                    hex,
                    site_type,
                });
            }
            sites::apply_enter_site(state, player_idx)?
        }

        LegalAction::InteractSite { healing } => {
            // Irreversible: handler sets checkpoint only after validation succeeds
            let site_type = state.players[player_idx].position
                .and_then(|hex| state.map.hexes.get(&hex.key()))
                .and_then(|h| h.site.as_ref())
                .map(|s| s.site_type);
            let heal_count = *healing;
            let mut result = sites::apply_interact_site(state, player_idx, heal_count, undo_stack)?;
            if let Some(st) = site_type {
                result.events.push(GameEvent::SiteInteractionCompleted {
                    player_id: player_id.clone(),
                    site_type: st,
                    interaction: "Heal".into(),
                    card_id: None,
                    healing: Some(heal_count),
                });
            }
            result
        }

        LegalAction::HealUnitAtSite { unit_instance_id } => {
            // Reversible: handler saves snapshot only after validation succeeds
            let site_type = state.players[player_idx].position
                .and_then(|hex| state.map.hexes.get(&hex.key()))
                .and_then(|h| h.site.as_ref())
                .map(|s| s.site_type);
            let unit_level = state.players[player_idx]
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
                .map(|u| u.level as u32);
            let mut result =
                sites::apply_heal_unit_at_site(state, player_idx, unit_instance_id, undo_stack)?;
            if let Some(st) = site_type {
                result.events.push(GameEvent::SiteInteractionCompleted {
                    player_id: player_id.clone(),
                    site_type: st,
                    interaction: "HealUnit".into(),
                    card_id: None,
                    healing: unit_level,
                });
            }
            result
        }

        LegalAction::SpendHealingOnUnit { unit_instance_id } => {
            // Reversible: handler saves snapshot only after validation succeeds
            sites::apply_spend_healing_on_unit(state, player_idx, unit_instance_id, undo_stack)?
        }

        LegalAction::PlunderSite => {
            // Irreversible: reputation loss + card draw (village not destroyed)
            undo_stack.set_checkpoint();
            sites::apply_plunder_site(state, player_idx)?
        }

        LegalAction::DeclinePlunder => {
            // Reversible: just clears pending
            undo_stack.save(state);
            sites::apply_decline_plunder(state, player_idx)?
        }

        LegalAction::ResolveGladeWound { choice } => {
            // Reversible when standalone; sets checkpoint internally if resuming end_turn.
            undo_stack.save(state);
            sites::apply_resolve_glade_wound(state, player_idx, choice, undo_stack)?
        }

        LegalAction::RecruitUnit {
            unit_id,
            offer_index,
            influence_cost,
        } => {
            // Reversible: handler saves snapshot only after validation succeeds
            units::apply_recruit_unit(
                state,
                player_idx,
                unit_id,
                *offer_index,
                *influence_cost,
                undo_stack,
            )?
        }

        LegalAction::ActivateUnit {
            unit_instance_id,
            ability_index,
        } => {
            // Reversible: handler saves snapshot only after validation succeeds
            // Look up unit info before activation (unit may become spent)
            let unit_info = state.players[player_idx].units.iter()
                .find(|u| u.instance_id == *unit_instance_id)
                .map(|u| u.unit_id.clone());
            let effect_desc = unit_info.as_ref()
                .and_then(|uid| mk_data::units::get_unit(uid.as_str()))
                .and_then(|def| def.abilities.get(*ability_index))
                .map(|slot| slot.ability.describe());
            let mut result = units::apply_activate_unit(
                state,
                player_idx,
                unit_instance_id,
                *ability_index,
                undo_stack,
            )?;
            // Always emit activation event so the log shows which unit was activated.
            // Choice-based abilities will additionally emit a ChoiceResolved event
            // when the player picks an option.
            if let Some(uid) = unit_info {
                result.events.push(GameEvent::UnitActivated {
                    player_id: player_id.clone(),
                    unit_id: uid,
                    effect_description: effect_desc,
                });
            }
            result
        }

        LegalAction::AssignDamageToHero {
            enemy_index,
            attack_index,
        } => {
            // Reversible: handler saves snapshot only after validation succeeds
            combat_actions::apply_assign_damage_to_hero(
                state,
                player_idx,
                *enemy_index,
                *attack_index,
                Some(undo_stack),
            )?
        }

        LegalAction::AssignDamageToUnit {
            enemy_index,
            attack_index,
            unit_instance_id,
        } => {
            // Reversible: handler saves snapshot only after validation succeeds
            combat_actions::apply_assign_damage_to_unit(
                state,
                player_idx,
                *enemy_index,
                *attack_index,
                unit_instance_id,
                Some(undo_stack),
            )?
        }

        LegalAction::ChooseLevelUpSkill {
            skill_index,
            from_common_pool,
        } => {
            // Irreversible: affects skill pools
            undo_stack.set_checkpoint();
            choices::apply_choose_level_up_skill(
                state,
                player_idx,
                *skill_index,
                *from_common_pool,
            )?
        }

        LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id } => {
            undo_stack.set_checkpoint();
            events.push(GameEvent::CardGained {
                player_id: player_id.clone(),
                card_id: advanced_action_id.clone(),
            });
            choices::apply_choose_level_up_advanced_action(
                state,
                player_idx,
                advanced_action_id,
            )?
        }

        LegalAction::ResolveCardEndTurnEffect { decision } => {
            undo_stack.set_checkpoint();
            choices::apply_resolve_card_end_turn_effect(state, player_idx, *decision)?
        }

        LegalAction::ResolveBannerProtection { remove_all } => {
            undo_stack.set_checkpoint();
            choices::apply_resolve_banner_protection(state, player_idx, *remove_all)?
        }

        LegalAction::EndTurn => {
            // Irreversible: set checkpoint
            undo_stack.set_checkpoint();
            events.push(GameEvent::TurnEnded {
                player_id: player_id.clone(),
            });
            turn_flow::apply_end_turn(state, player_idx)?
        }

        LegalAction::DeclareRest => {
            // Reversible: save snapshot
            undo_stack.save(state);
            events.push(GameEvent::Rested {
                player_id: player_id.clone(),
            });
            turn_flow::apply_declare_rest(state, player_idx)
        }

        LegalAction::CompleteRest { discard_hand_index } => {
            // Reversible: save snapshot (no RNG involved).
            undo_stack.save(state);
            events.push(GameEvent::RestCompleted {
                player_id: player_id.clone(),
            });
            turn_flow::apply_complete_rest(state, player_idx, *discard_hand_index)?
        }

        LegalAction::ResolveAttack => {
            // Irreversible: attack resolution (defeats enemies, triggers abilities)
            undo_stack.set_checkpoint();
            combat_actions::apply_resolve_attack(state, player_idx)?
        }

        LegalAction::EndCombatPhase => {
            if crate::cooperative_assault::cooperative_damage_assignee(state).is_some() {
                return Err(ApplyError::InternalError(
                    "EndCombatPhase: cooperative damage still unresolved".into(),
                ));
            }
            // Irreversible: set checkpoint
            undo_stack.set_checkpoint();
            combat_actions::apply_end_combat_phase(state, player_idx)?
        }

        LegalAction::UseSkill { skill_id } => {
            // Reversible unless skill reveals hidden info or consumes RNG
            undo_stack.save(state);
            let effect_desc = mk_data::skills::get_skill_description(skill_id.as_str());
            events.push(GameEvent::SkillUsed {
                player_id: player_id.clone(),
                skill_id: skill_id.clone(),
                effect_description: effect_desc,
            });
            skills::apply_use_skill(state, player_idx, skill_id, undo_stack)?
        }

        LegalAction::ReturnInteractiveSkill { skill_id } => {
            // Irreversible: cross-player turn boundary action must not be rolled back by active player's undo.
            undo_stack.set_checkpoint();
            events.push(GameEvent::InteractiveSkillReturned {
                player_id: player_id.clone(),
                skill_id: skill_id.clone(),
            });
            skills_interactive::apply_return_interactive_skill(state, player_idx, skill_id)?
        }

        LegalAction::SubsetSelect { index } => {
            // Lazy creation: save undo when creating SubsetSelectionState from combat context
            let is_first_select = state.players[player_idx].pending.active.is_none();
            if is_first_select {
                undo_stack.save(state);
            }
            // No undo save for subsequent selects (only mutates pending.active.selected)
            let r = tactics::apply_subset_select(state, player_idx, *index, undo_stack)?;
            // Emit start event on first select
            if is_first_select {
                let kind_label = match &state.players[player_idx].pending.active {
                    Some(mk_types::pending::ActivePending::SubsetSelection(ss)) => {
                        subset_selection_kind_label(&ss.kind)
                    }
                    _ => "selection".to_string(),
                };
                events.push(GameEvent::SubsetSelectionStarted {
                    player_id: player_id.clone(),
                    kind: kind_label,
                });
            }
            r
        }

        LegalAction::SubsetConfirm => {
            // Extract subset info before confirm consumes it
            let (kind_label, count) = match &state.players[player_idx].pending.active {
                Some(mk_types::pending::ActivePending::SubsetSelection(ss)) => {
                    (subset_selection_kind_label(&ss.kind), ss.selected.len())
                }
                _ => ("selection".to_string(), 0),
            };
            // AttackTargets & RestWoundDiscard: reversible (no RNG or hidden info).
            // Rethink, MidnightMeditation, ManaSearch: irreversible (RNG shuffle / die reroll).
            let is_reversible_subset = matches!(
                &state.players[player_idx].pending.active,
                Some(mk_types::pending::ActivePending::SubsetSelection(ss))
                    if matches!(
                        ss.kind,
                        mk_types::pending::SubsetSelectionKind::AttackTargets { .. }
                            | mk_types::pending::SubsetSelectionKind::RestWoundDiscard { .. }
                    )
            );
            if is_reversible_subset {
                undo_stack.save(state);
            } else {
                undo_stack.set_checkpoint();
            }
            events.push(GameEvent::SubsetSelectionConfirmed {
                player_id: player_id.clone(),
                kind: kind_label,
                count,
            });
            tactics::apply_subset_confirm(state, player_idx, undo_stack)?
        }

        LegalAction::AnnounceEndOfRound => {
            // Irreversible: affects game flow for all players
            undo_stack.set_checkpoint();
            turn_flow::apply_announce_end_of_round(state, player_idx)?
        }

        LegalAction::ForfeitTurn => {
            // Irreversible: skips turn without site benefits
            undo_stack.set_checkpoint();
            events.push(GameEvent::TurnEnded {
                player_id: player_id.clone(),
            });
            turn_flow::apply_forfeit_turn(state, player_idx)?
        }

        LegalAction::Undo => {
            let r = turn_flow::apply_undo(state, undo_stack)?;
            events.push(GameEvent::Undone {
                player_id: player_id.clone(),
            });
            r
        }

        LegalAction::ResolveSourceOpeningReroll { reroll } => {
            // Irreversible: RNG may be consumed
            undo_stack.set_checkpoint();
            skills_interactive::apply_resolve_source_opening_reroll(state, player_idx, *reroll)?
        }

        LegalAction::ResolveTraining { selection_index } => {
            // Reversible unless offer deck replenishment reveals a new card
            undo_stack.save(state);
            crate::effect_queue::apply_resolve_training(state, player_idx, *selection_index, undo_stack)?
        }

        LegalAction::ResolveBookOfWisdom { selection_index } => {
            undo_stack.save(state);
            crate::effect_queue::apply_resolve_book_of_wisdom(state, player_idx, *selection_index, undo_stack)?
        }

        LegalAction::ResolveTomeOfAllSpells { selection_index } => {
            undo_stack.save(state);
            crate::effect_queue::apply_resolve_tome_of_all_spells(state, player_idx, *selection_index, undo_stack)?
        }

        LegalAction::ResolveCircletOfProficiency { selection_index } => {
            undo_stack.save(state);
            choices::apply_resolve_circlet_of_proficiency(state, player_idx, *selection_index, undo_stack)?
        }

        LegalAction::ResolveMaximalEffect { hand_index } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            choices::apply_resolve_maximal_effect(state, player_idx, *hand_index, undo_stack)?
        }

        LegalAction::ResolveMeditation {
            selection_index,
            place_on_top,
        } => {
            undo_stack.save(state);
            choices::apply_resolve_meditation(state, player_idx, *selection_index, *place_on_top)?
        }

        LegalAction::MeditationDoneSelecting => {
            undo_stack.save(state);
            choices::apply_meditation_done_selecting(state, player_idx)?
        }

        LegalAction::ProposeCooperativeAssault {
            hex_coord,
            invited_player_idxs,
            distribution,
        } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            crate::cooperative_assault::apply_propose(
                state,
                player_idx,
                *hex_coord,
                invited_player_idxs,
                distribution,
            )?;
            ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            }
        }

        LegalAction::RespondToCooperativeProposal { accept } => {
            // Irreversible: RNG shuffle on agreement
            undo_stack.set_checkpoint();
            crate::cooperative_assault::apply_respond(state, player_idx, *accept)?;
            ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            }
        }

        LegalAction::CancelCooperativeProposal => {
            // Reversible: save snapshot
            undo_stack.save(state);
            crate::cooperative_assault::apply_cancel(state, player_idx)?;
            ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            }
        }

        LegalAction::BuyArtifact => {
            // Irreversible: handler sets checkpoint only after validation succeeds
            sites::apply_buy_artifact(state, player_idx, undo_stack)?
        }

        LegalAction::BuyCityAdvancedAction {
            card_id,
            offer_index,
        } => {
            // Irreversible: handler sets checkpoint only after validation succeeds
            sites::apply_buy_city_advanced_action(
                state,
                player_idx,
                card_id,
                *offer_index,
                undo_stack,
            )?
        }

        LegalAction::BuyCityAdvancedActionFromDeck => {
            // Irreversible: handler sets checkpoint only after validation succeeds
            sites::apply_buy_city_aa_from_deck(state, player_idx, undo_stack)?
        }

        LegalAction::AddEliteToOffer => {
            // Irreversible: handler sets checkpoint only after validation succeeds
            sites::apply_add_elite_to_offer(state, player_idx, undo_stack)?
        }

        LegalAction::SelectArtifact { card_id } => {
            // Irreversible: modifies artifact deck
            undo_stack.set_checkpoint();
            sites::apply_select_artifact(state, player_idx, card_id)?
        }

        LegalAction::BuySpell {
            card_id,
            offer_index,
            mana_color,
        } => {
            // Irreversible: handler sets checkpoint only after validation succeeds
            let cid = card_id.clone();
            let site_type = state.players[player_idx].position
                .and_then(|hex| state.map.hexes.get(&hex.key()))
                .and_then(|h| h.site.as_ref())
                .map(|s| s.site_type)
                .unwrap_or(SiteType::Monastery);
            let mut result = sites::apply_buy_spell(
                state,
                player_idx,
                card_id,
                *offer_index,
                *mana_color,
                undo_stack,
            )?;
            result.events.push(GameEvent::SiteInteractionCompleted {
                player_id: player_id.clone(),
                site_type,
                interaction: "BuySpell".into(),
                card_id: Some(cid),
                healing: None,
            });
            result
        }

        LegalAction::LearnAdvancedAction {
            card_id,
            offer_index,
        } => {
            // Reversible: handler saves snapshot only after validation succeeds
            let cid = card_id.clone();
            let site_type = state.players[player_idx].position
                .and_then(|hex| state.map.hexes.get(&hex.key()))
                .and_then(|h| h.site.as_ref())
                .map(|s| s.site_type)
                .unwrap_or(SiteType::Monastery);
            let mut result = sites::apply_learn_advanced_action(
                state,
                player_idx,
                card_id,
                *offer_index,
                undo_stack,
            )?;
            result.events.push(GameEvent::SiteInteractionCompleted {
                player_id: player_id.clone(),
                site_type,
                interaction: "LearnAdvancedAction".into(),
                card_id: Some(cid),
                healing: None,
            });
            result
        }

        LegalAction::BurnMonastery => {
            // Irreversible: RNG consumed for enemy draw
            undo_stack.set_checkpoint();
            sites::apply_burn_monastery(state, player_idx)?
        }

        LegalAction::SelectReward { card_id, unit_id, .. } => {
            // Irreversible: modifies offers
            undo_stack.set_checkpoint();
            events.push(GameEvent::RewardSelected {
                player_id: player_id.clone(),
                card_id: card_id.clone(),
            });
            sites::apply_select_reward(state, player_idx, card_id, unit_id.as_ref())?
        }

        LegalAction::AltarTribute { mana_sources } => {
            // Irreversible: consumes mana, grants fame
            undo_stack.set_checkpoint();
            sites::apply_altar_tribute(state, player_idx, mana_sources)?
        }

        LegalAction::AssignBanner {
            hand_index,
            card_id,
            unit_instance_id,
        } => {
            // Free action: save snapshot (reversible)
            undo_stack.save(state);
            sites::apply_assign_banner(state, player_idx, *hand_index, card_id, unit_instance_id)?
        }

        LegalAction::UseBannerCourage { unit_instance_id } => {
            // Free action: save snapshot (reversible)
            undo_stack.save(state);
            sites::apply_use_banner_courage(state, player_idx, unit_instance_id)?
        }

        LegalAction::UseBannerFear {
            unit_instance_id,
            enemy_instance_id,
            attack_index,
        } => {
            // Reversible: save snapshot
            undo_stack.save(state);
            sites::apply_use_banner_fear(state, player_idx, unit_instance_id, enemy_instance_id, *attack_index)?
        }

        LegalAction::ConvertMoveToAttack {
            move_points,
            attack_type,
        } => {
            undo_stack.save(state);
            conversions::apply_convert_move_to_attack(state, player_idx, *move_points, *attack_type)?
        }

        LegalAction::ConvertInfluenceToBlock {
            influence_points,
            element,
        } => {
            undo_stack.save(state);
            conversions::apply_convert_influence_to_block(state, player_idx, *influence_points, *element)?
        }

        LegalAction::ApplyBlockBoost { element } => {
            undo_stack.save(state);
            conversions::apply_block_boost(state, player_idx, *element)?
        }

        LegalAction::PayHeroesAssaultInfluence => {
            // Reversible: handler saves snapshot only after validation succeeds
            conversions::apply_pay_heroes_assault_influence(state, player_idx, undo_stack)?
        }

        LegalAction::PayThugsDamageInfluence { unit_instance_id } => {
            // Reversible: handler saves snapshot only after validation succeeds
            conversions::apply_pay_thugs_damage_influence(
                state,
                player_idx,
                unit_instance_id,
                undo_stack,
            )?
        }

        LegalAction::ResolveUnitMaintenance {
            unit_instance_id,
            keep_unit,
            crystal_color,
            new_mana_token_color,
        } => {
            undo_stack.set_checkpoint();
            conversions::apply_resolve_unit_maintenance(
                state,
                player_idx,
                unit_instance_id,
                *keep_unit,
                *crystal_color,
                *new_mana_token_color,
            )?
        }

        LegalAction::ResolveHexCostReduction { coordinate } => {
            undo_stack.save(state);
            conversions::apply_resolve_hex_cost_reduction(state, player_idx, *coordinate)?
        }

        LegalAction::ResolveTerrainCostReduction { terrain } => {
            undo_stack.save(state);
            conversions::apply_resolve_terrain_cost_reduction(state, player_idx, *terrain)?
        }

        LegalAction::ResolveCrystalRollColor { color } => {
            // Irreversible: RNG consumed
            undo_stack.set_checkpoint();
            sites::apply_resolve_crystal_roll_color(state, player_idx, *color)?
        }

        LegalAction::ForfeitUnitReward => {
            undo_stack.set_checkpoint();
            sites::apply_forfeit_unit_reward(state, player_idx)?
        }

        LegalAction::DisbandUnitForReward {
            unit_instance_id,
            reward_unit_id,
        } => {
            undo_stack.set_checkpoint();
            sites::apply_disband_unit_for_reward(state, player_idx, unit_instance_id, reward_unit_id)?
        }
    };

    // Custom pending actions may have several phases or install another pending
    // while resolving an inner effect. Preserve the outer sequence behind any
    // inner sequence and resume only when the current pending is finished.
    if matches!(action,
        LegalAction::ResolveDiscardForBonus { .. }
        | LegalAction::ResolveDecompose { .. }
        | LegalAction::ResolveTraining { .. }
        | LegalAction::ResolveBookOfWisdom { .. }
        | LegalAction::ResolveTomeOfAllSpells { .. }
        | LegalAction::ResolveCircletOfProficiency { .. }
        | LegalAction::ResolveMaximalEffect { .. }
        | LegalAction::ResolveMeditation { .. }
        | LegalAction::MeditationDoneSelecting
        | LegalAction::ResolveHexCostReduction { .. }
        | LegalAction::ResolveTerrainCostReduction { .. }
    ) {
        crate::effect_queue::continuation::resume_custom_pending(state, player_idx, Some(undo_stack));
    }

    if let Some(combat) = &mut state.combat {
        combat_actions::prune_defeated_attack_targets(combat);
    }

    // Cross-player boundary: any action executed by a non-active player must not
    // be undoable by the active player.
    if is_cross_player_action {
        undo_stack.set_checkpoint();
    }

    // Post-action event generation based on state deltas
    let mut delta_events = Vec::new();
    let post_position = state.players[player_idx].position;
    if post_position != pre_position {
        if let (Some(from), Some(to)) = (pre_position, post_position) {
            delta_events.push(GameEvent::PlayerMoved {
                player_id: player_id.clone(),
                from,
                to,
            });
        }
    }

    // Detect combat start/end
    let completed_combat = state.completed_combat.take();
    let post_combat = state.combat.is_some();
    if !pre_combat && post_combat {
        if let Some(hex) = post_position {
            let enemy_ids = state.combat.as_ref().map(|c| {
                c.enemies.iter().map(|e| e.enemy_id.clone()).collect()
            });
            delta_events.push(GameEvent::CombatStarted {
                player_id: player_id.clone(),
                hex,
                enemy_ids,
            });
        }
    } else if pre_combat && !post_combat {
        // Combat ended: report the outcome recorded as it finished. Fame adds any
        // change from the ending action itself (e.g. Dueling bonus, Keep halving).
        if let Some(outcome) = completed_combat {
            let fame_delta = i64::from(state.players[player_idx].fame) - i64::from(pre_fame);
            let combat_fame = (i64::from(outcome.fame_gained) + fame_delta).max(0) as u32;
            delta_events.push(GameEvent::CombatEnded {
                player_id: player_id.clone(),
                victory: Some(outcome.victory),
                total_fame_gained: Some(combat_fame),
                enemies_defeated: Some(outcome.enemies_defeated),
            });
        }
    }

    // Detect fame gain
    let post_fame = state.players[player_idx].fame;
    if post_fame > pre_fame {
        delta_events.push(GameEvent::FameGained {
            player_id: player_id.clone(),
            amount: post_fame - pre_fame,
        });
    }

    // Detect wound gain (count across all zones so drawing a wound from deck doesn't trigger)
    let post_wound_count = {
        let p = &state.players[player_idx];
        p.hand.iter().chain(p.deck.iter()).chain(p.discard.iter()).chain(p.play_area.iter())
            .filter(|c| c.as_str() == "wound")
            .count()
    };
    for _ in pre_wound_count..post_wound_count {
        delta_events.push(GameEvent::WoundTaken {
            player_id: player_id.clone(),
        });
    }

    // Detect level up
    let post_level = state.players[player_idx].level;
    if post_level > pre_level {
        delta_events.push(GameEvent::LevelUp {
            player_id: player_id.clone(),
            new_level: post_level,
        });
    }

    // Detect enemy defeats
    if let Some(combat) = &state.combat {
        for enemy in &combat.enemies {
            if enemy.is_defeated && !pre_defeated.contains(&enemy.instance_id) {
                let fame = if enemy.summoned_by_instance_id.is_some() {
                    Some(0)
                } else {
                    mk_data::enemies::get_enemy(enemy.enemy_id.as_str())
                        .map(|def| def.fame)
                };
                delta_events.push(GameEvent::EnemyDefeated {
                    player_id: player_id.clone(),
                    enemy_id: enemy.enemy_id.clone(),
                    fame_gained: fame,
                });
            }
        }
    }

    // Detect crystal gains
    let post_crystals = state.players[player_idx].crystals;
    for (color, pre, post) in [
        (BasicManaColor::Red, pre_crystals.red, post_crystals.red),
        (BasicManaColor::Blue, pre_crystals.blue, post_crystals.blue),
        (BasicManaColor::Green, pre_crystals.green, post_crystals.green),
        (BasicManaColor::White, pre_crystals.white, post_crystals.white),
    ] {
        for _ in pre..post {
            delta_events.push(GameEvent::CrystalGained {
                player_id: player_id.clone(),
                color,
            });
        }
    }

    // Detect reputation change
    let post_reputation = state.players[player_idx].reputation;
    if post_reputation != pre_reputation {
        delta_events.push(GameEvent::ReputationChanged {
            player_id: player_id.clone(),
            old_value: pre_reputation,
            new_value: post_reputation,
        });
    }

    roster_delta_events(
        &pre_units,
        &roster_snapshot(&state.players[player_idx]),
        &player_id,
        &mut delta_events,
    );

    // Detect skill gain
    for skill in &state.players[player_idx].skills {
        if !pre_skills.contains(skill) {
            delta_events.push(GameEvent::SkillGained {
                player_id: player_id.clone(),
                skill_id: skill.clone(),
            });
        }
    }

    // Detect combat phase change (unless action already emitted CombatPhaseChanged with summary)
    let post_combat_phase = state.combat.as_ref().map(|c| c.phase);
    if post_combat_phase != pre_combat_phase {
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

    // Detect game end
    if result.game_ended {
        delta_events.push(GameEvent::GameEnded {
            reason: "game_over".to_string(),
        });
    }

    // Emit choice rewards and state deltas before any turn or round transition.
    let mut merged = events;
    let transition_start = result.events.iter()
        .position(|event| matches!(event, GameEvent::RoundEnded { .. } | GameEvent::TurnStarted { .. }))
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
            player_id: player_id.clone(),
            action_type: action_type_label(action),
            detail: action_detail(action),
        });
    }

    // Increment epoch after every action
    state.action_epoch += 1;

    Ok(result)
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

/// Derive a human-readable label for a SubsetSelectionKind.
fn subset_selection_kind_label(kind: &mk_types::pending::SubsetSelectionKind) -> String {
    use mk_types::pending::SubsetSelectionKind;
    match kind {
        SubsetSelectionKind::Rethink => "rethink".to_string(),
        SubsetSelectionKind::MidnightMeditation => "midnight_meditation".to_string(),
        SubsetSelectionKind::ManaSearch { .. } => "mana_search".to_string(),
        SubsetSelectionKind::AttackTargets { .. } => "attack_targets".to_string(),
        SubsetSelectionKind::RestWoundDiscard { .. } => "rest_wound_discard".to_string(),
    }
}

/// Derive a human-readable label for a LegalAction variant.
fn action_type_label(action: &LegalAction) -> String {
    match action {
        LegalAction::SelectTactic { .. } => "SelectTactic".to_string(),
        LegalAction::PlayCardBasic { .. } => "PlayCardBasic".to_string(),
        LegalAction::PlayCardPowered { .. } => "PlayCardPowered".to_string(),
        LegalAction::PlayCardSideways { .. } => "PlayCardSideways".to_string(),
        LegalAction::Move { .. } => "Move".to_string(),
        LegalAction::Explore { .. } => "Explore".to_string(),
        LegalAction::ChallengeRampaging { .. } => "ChallengeRampaging".to_string(),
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
        LegalAction::InteractSite { .. } => "InteractSite".to_string(),
        LegalAction::HealUnitAtSite { .. } => "HealUnitAtSite".to_string(),
        LegalAction::SpendHealingOnUnit { .. } => "SpendHealingOnUnit".to_string(),
        LegalAction::PlunderSite => "PlunderSite".to_string(),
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
        LegalAction::ReturnInteractiveSkill { .. } => "ReturnInteractiveSkill".to_string(),
        LegalAction::SubsetSelect { .. } => "SubsetSelect".to_string(),
        LegalAction::SubsetConfirm => "SubsetConfirm".to_string(),
        LegalAction::AnnounceEndOfRound => "AnnounceEndOfRound".to_string(),
        LegalAction::ForfeitTurn => "ForfeitTurn".to_string(),
        LegalAction::Undo => "Undo".to_string(),
        LegalAction::BuyArtifact => "BuyArtifact".to_string(),
        LegalAction::BuyCityAdvancedAction { .. } => "BuyCityAdvancedAction".to_string(),
        LegalAction::BuyCityAdvancedActionFromDeck => "BuyCityAdvancedActionFromDeck".to_string(),
        LegalAction::AddEliteToOffer => "AddEliteToOffer".to_string(),
        LegalAction::SelectArtifact { .. } => "SelectArtifact".to_string(),
        LegalAction::BuySpell { .. } => "BuySpell".to_string(),
        LegalAction::LearnAdvancedAction { .. } => "LearnAdvancedAction".to_string(),
        LegalAction::BurnMonastery => "BurnMonastery".to_string(),
        LegalAction::SelectReward { .. } => "SelectReward".to_string(),
        LegalAction::AltarTribute { .. } => "AltarTribute".to_string(),
        LegalAction::AssignBanner { .. } => "AssignBanner".to_string(),
        LegalAction::UseBannerCourage { .. } => "UseBannerCourage".to_string(),
        LegalAction::UseBannerFear { .. } => "UseBannerFear".to_string(),
        LegalAction::ConvertMoveToAttack { .. } => "ConvertMoveToAttack".to_string(),
        LegalAction::ConvertInfluenceToBlock { .. } => "ConvertInfluenceToBlock".to_string(),
        LegalAction::ApplyBlockBoost { .. } => "ApplyBlockBoost".to_string(),
        LegalAction::PayHeroesAssaultInfluence => "PayHeroesAssaultInfluence".to_string(),
        LegalAction::PayThugsDamageInfluence { .. } => "PayThugsDamageInfluence".to_string(),
        LegalAction::ResolveUnitMaintenance { .. } => "ResolveUnitMaintenance".to_string(),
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
        LegalAction::RespondToCooperativeProposal { .. } => "RespondToCooperativeProposal".to_string(),
        LegalAction::CancelCooperativeProposal => "CancelCooperativeProposal".to_string(),
    }
}

/// Derive a human-readable detail string for a LegalAction variant.
///
/// Returns `None` when the action type label is self-explanatory.
fn action_detail(action: &LegalAction) -> Option<String> {
    match action {
        LegalAction::ResolveTerrainCostReduction { terrain } => {
            Some(format!("{terrain:?}"))
        }
        LegalAction::ResolveHexCostReduction { coordinate } => {
            Some(format!("hex ({}, {})", coordinate.q, coordinate.r))
        }
        LegalAction::ConvertMoveToAttack { move_points, attack_type } => {
            Some(format!("{move_points} move → {attack_type:?}"))
        }
        LegalAction::ConvertInfluenceToBlock { influence_points, element } => {
            let elem = element.map_or("Physical".to_string(), |e| format!("{e:?}"));
            Some(format!("{influence_points} influence → {elem} Block"))
        }
        LegalAction::ApplyBlockBoost { element } => {
            Some(format!("{element:?}"))
        }
        LegalAction::SpendMoveOnCumbersome { enemy_instance_id } => {
            Some(format!("{enemy_instance_id}"))
        }
        LegalAction::DeclareBlock { enemy_instance_id, .. } => {
            Some(format!("{enemy_instance_id}"))
        }
        LegalAction::AssignDamageToHero { .. } => {
            Some("to hero".to_string())
        }
        LegalAction::AssignDamageToUnit { unit_instance_id, .. } => {
            Some(format!("to {unit_instance_id}"))
        }
        LegalAction::ResolveBannerProtection { remove_all } => {
            Some(if *remove_all { "remove wounds".to_string() } else { "keep wounds".to_string() })
        }
        LegalAction::ResolveSourceOpeningReroll { reroll } => {
            Some(if *reroll { "reroll".to_string() } else { "keep".to_string() })
        }
        LegalAction::ResolveCardEndTurnEffect { decision } => {
            Some(match decision {
                CardEndTurnDecision::Accept => "place on deck".to_string(),
                CardEndTurnDecision::Skip => "skip".to_string(),
                CardEndTurnDecision::SelectDiscard { discard_index } => {
                    format!("reclaim discard card {discard_index:?}")
                }
            })
        }
        LegalAction::ResolveCrystalRollColor { color } => {
            Some(format!("{color:?}"))
        }
        LegalAction::ResolveGladeWound { choice } => {
            Some(format!("{choice:?}"))
        }
        LegalAction::Move { target, cost } => {
            Some(format!("to ({}, {}) cost {cost}", target.q, target.r))
        }
        LegalAction::Explore { target_center } => {
            Some(format!("toward ({}, {})", target_center.q, target_center.r))
        }
        LegalAction::ResolveTacticDecision { data: TacticDecisionData::ManaSteal { die_index } } => {
            Some(format!("die #{die_index}"))
        }
        LegalAction::ResolveTacticDecision { .. } => None,
        LegalAction::PayThugsDamageInfluence { unit_instance_id } => {
            Some(format!("{unit_instance_id}"))
        }
        LegalAction::SelectArtifact { card_id } => {
            Some(format!("{card_id}"))
        }
        LegalAction::AltarTribute { mana_sources } => {
            Some(format!("{} mana", mana_sources.len()))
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

// =============================================================================
// Gap 1: Convert Move to Attack / Influence to Block
// =============================================================================

// Conversion functions delegated to conversions module

// =============================================================================
// Tests
// =============================================================================

/// Look up an enemy's display name from its combat instance ID.
fn enemy_name_for_desc(instance_id: &str, state: &GameState) -> String {
    state.combat.as_ref()
        .and_then(|c| c.enemies.iter().find(|e| e.instance_id.as_str() == instance_id))
        .and_then(|e| mk_data::enemies::get_enemy(e.enemy_id.as_str()))
        .map(|def| def.name.to_string())
        .unwrap_or_else(|| instance_id.to_string())
}

/// Generate a human-readable description for a choice resolution when the
/// option's `describe()` returns `None` (e.g. `Noop` options in Blood of Ancients).
fn describe_choice_resolution(
    resolution: &mk_types::pending::ChoiceResolution,
    choice_index: usize,
    state: &GameState,
    player_idx: usize,
) -> Option<String> {
    use mk_types::pending::ChoiceResolution;
    match resolution {
        ChoiceResolution::BloodBasicManaSelect { .. }
        | ChoiceResolution::BloodBasicAaSelect { .. }
        | ChoiceResolution::BloodPoweredWoundSelect
        | ChoiceResolution::BloodPoweredAaSelect => {
            crate::effect_queue::describe_blood_of_ancients_choice(resolution, choice_index, state)
        }
        ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors }
        | ChoiceResolution::CrystalMasteryGainColor { eligible_colors } => {
            eligible_colors.get(choice_index).map(|c| format!("Gain {:?} crystal", c))
        }
        ChoiceResolution::ManaMeltdownColorSelect { available_colors } => {
            available_colors.get(choice_index).map(|c| format!("Sacrifice {:?} crystals", c))
        }
        ChoiceResolution::UniversalPowerMana { available_colors } => {
            available_colors.get(choice_index).map(|c| format!("Spend {:?} mana", c))
        }
        ChoiceResolution::ManaStormDieSelect { die_colors, .. } => {
            die_colors.get(choice_index).map(|c| crate::effect_queue::describe_mana_storm_die(*c))
        }
        ChoiceResolution::ManaClaimDieSelect { die_colors, .. } => {
            die_colors.get(choice_index).map(|c| format!("Claim {:?} die", c))
        }
        ChoiceResolution::SpellForgeCrystal { spell_entries, .. } => {
            spell_entries.get(choice_index).map(|(_, c)| crate::effect_queue::describe_spell_forge_crystal(*c))
        }
        ChoiceResolution::ReadyUnitTarget { eligible_unit_indices } => {
            eligible_unit_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx].units.get(idx)
                    .map(|u| format!("Ready {}", u.unit_id))
            })
        }
        ChoiceResolution::HealUnitTarget { eligible_unit_indices } => {
            eligible_unit_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx].units.get(idx)
                    .map(|u| format!("Heal {}", u.unit_id))
            })
        }
        ChoiceResolution::EnergyFlowTarget { eligible_unit_indices, .. }
        | ChoiceResolution::SelectUnitModifier { eligible_unit_indices } => {
            eligible_unit_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx].units.get(idx)
                    .map(|u| format!("Select {}", u.unit_id))
            })
        }
        ChoiceResolution::ReadyUnitsBudgetSelect { eligible_unit_indices, .. } => {
            if choice_index == 0 {
                Some("Done".to_string())
            } else {
                eligible_unit_indices.get(choice_index - 1).and_then(|&idx| {
                    state.players[player_idx].units.get(idx)
                        .map(|u| format!("Ready {}", u.unit_id))
                })
            }
        }
        ChoiceResolution::CallToArmsUnitSelect { eligible_unit_indices }
        | ChoiceResolution::FreeRecruitTarget { eligible_unit_indices } => {
            eligible_unit_indices.get(choice_index).and_then(|&idx| {
                state.offers.units.get(idx).map(|uid| format!("Select {}", uid))
            })
        }
        ChoiceResolution::CallToArmsAbilitySelect { ability_entries } => {
            ability_entries.get(choice_index).map(|(_, effect)| crate::effect_queue::describe_call_to_arms_ability(effect))
        }
        ChoiceResolution::DuelingTarget { eligible_enemy_ids }
        | ChoiceResolution::KnowYourPreyTarget { eligible_enemy_ids }
        | ChoiceResolution::NaturesVengeanceTarget { eligible_enemy_ids, .. } => {
            eligible_enemy_ids.get(choice_index).map(|id| {
                format!("Target {}", enemy_name_for_desc(id, state))
            })
        }
        ChoiceResolution::CurseTarget { eligible_enemy_ids } => {
            eligible_enemy_ids.get(choice_index).map(|id| {
                format!("Curse {}", enemy_name_for_desc(id, state))
            })
        }
        ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids } => {
            eligible_enemy_ids.get(choice_index).map(|id| {
                format!("Possess {}", enemy_name_for_desc(id, state))
            })
        }
        ChoiceResolution::ForkedLightningTarget { remaining, already_targeted } => {
            if let Some(ref combat) = state.combat {
                let eligible: Vec<String> = combat.enemies.iter()
                    .filter(|e| !e.is_defeated && !already_targeted.contains(&e.instance_id.as_str().to_string()))
                    .map(|e| e.instance_id.as_str().to_string())
                    .collect();
                if *remaining < 3 && choice_index == eligible.len() {
                    Some("Done".to_string())
                } else {
                    eligible.get(choice_index).map(|id| {
                        format!("Target {}", enemy_name_for_desc(id, state))
                    })
                }
            } else {
                None
            }
        }
        ChoiceResolution::WingsOfNightTarget { eligible_enemy_ids, targets_so_far } => {
            if *targets_so_far > 0 && choice_index == 0 {
                Some("Done".to_string())
            } else {
                let offset = if *targets_so_far > 0 { 1 } else { 0 };
                eligible_enemy_ids.get(choice_index - offset).map(|id| {
                    format!("Target {}", enemy_name_for_desc(id, state))
                })
            }
        }
        // Card-targeting resolutions
        ChoiceResolution::BoostTarget { eligible_hand_indices } => {
            eligible_hand_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx].hand.get(idx)
                    .map(|cid| format!("Boost {}", cid))
            })
        }
        ChoiceResolution::DiscardThenContinue { eligible_indices } => {
            eligible_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx].hand.get(idx)
                    .map(|cid| format!("Discard {}", cid))
            })
        }
        ChoiceResolution::ShapeshiftCardSelect { options } => {
            options.get(choice_index).map(|opt| format!("Transform {}", opt.card_id))
        }
        ChoiceResolution::DiscardForCrystalSelect { eligible_card_ids, optional } => {
            if *optional && choice_index == 0 {
                Some("Skip".to_string())
            } else {
                let offset = if *optional { 1 } else { 0 };
                eligible_card_ids.get(choice_index - offset)
                    .map(|cid| format!("Discard {}", cid))
            }
        }
        ChoiceResolution::InvocationDiscard { options } => {
            options.get(choice_index).map(|opt| {
                format!("Discard {} for {:?} mana", opt.card_id, opt.mana_color)
            })
        }
        ChoiceResolution::MagicTalentSpellSelect { spell_entries } => {
            crate::effect_queue::describe_magic_talent_spell(spell_entries, choice_index)
        }
        ChoiceResolution::MagicTalentGainSelect { gain_entries } => {
            crate::effect_queue::describe_magic_talent_gain(gain_entries, choice_index)
        }
        // Mana/token-targeting resolutions
        ChoiceResolution::PureMagicConsume { token_colors } => {
            token_colors.get(choice_index).map(|c| format!("Spend {:?} mana", c))
        }
        ChoiceResolution::ManaBoltTokenSelect { token_options } => {
            token_options.get(choice_index).map(|(color, ..)| format!("Spend {:?} mana", color))
        }
        ChoiceResolution::SacrificePairSelect { pair_options } => {
            pair_options.get(choice_index).map(|(a, b, ..)| format!("Sacrifice {:?}+{:?}", a, b))
        }
        ChoiceResolution::RegenerateMana { sources, .. } => {
            sources.get(choice_index).map(|src| match src {
                mk_types::pending::RegenerateManaSource::Token(c) => format!("Spend {:?} token", c),
                mk_types::pending::RegenerateManaSource::Crystal(c) => format!("Spend {:?} crystal", c),
                mk_types::pending::RegenerateManaSource::SourceDie(c) => format!("Take {:?} die", c),
            })
        }
        ChoiceResolution::ManaSourceSelect { payments, .. } => {
            payments.get(choice_index).map(mk_types::pending::CardManaPayment::describe)
        }
        ChoiceResolution::PolarizationConvert { options } => {
            options.get(choice_index).map(|opt| {
                format!("{:?} {:?} → {:?}", opt.source_type, opt.source_color, opt.target_color)
            })
        }
        ChoiceResolution::MindReadColorSelect { eligible_colors } => {
            eligible_colors.get(choice_index).map(|color| format!("Gain {:?} crystal", color))
        }
        ChoiceResolution::ManaClaimModeSelect { color, .. } => {
            Some(if choice_index == 0 {
                format!("Burst: gain 3 {:?} tokens", color)
            } else {
                format!("Sustained: gain 1 {:?} token/turn", color)
            })
        }
        ChoiceResolution::SecretWaysLake | ChoiceResolution::SongOfWindLake => {
            Some(if choice_index == 0 { "Skip".to_string() } else { "Pay Blue mana for lake movement".to_string() })
        }
        ChoiceResolution::RitualOfPainDiscard { .. } => {
            Some(if choice_index == 0 { "Skip".to_string() } else { format!("Discard {} wound(s)", choice_index) })
        }
        ChoiceResolution::CurseMode { .. } => {
            Some(if choice_index == 0 { "Attack -2".to_string() } else { "Armor -1".to_string() })
        }
        ChoiceResolution::CurseAttackIndex { .. } => {
            Some(format!("Target attack {}", choice_index + 1))
        }
        ChoiceResolution::PuppetMasterSelectToken { token_indices } => {
            token_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx].kept_enemy_tokens.get(idx)
                    .map(|eid| format!("Use {} token", eid.name))
            })
        }
        ChoiceResolution::PuppetMasterUseMode { attack_value, attack_element, block_value, block_element, .. } => {
            Some(if choice_index == 0 {
                format!("{} {:?} Attack", attack_value, attack_element)
            } else {
                format!("{} {:?} Block", block_value, block_element)
            })
        }
        ChoiceResolution::ShapeshiftTypeSelect { original_type, amount, .. } => {
            use mk_types::modifier::ShapeshiftTarget;
            let all = [ShapeshiftTarget::Move, ShapeshiftTarget::Attack, ShapeshiftTarget::Block];
            let available: Vec<_> = all.iter().filter(|&&t| t != *original_type).collect();
            available.get(choice_index).map(|t| format!("{} {:?}", amount, t))
        }
        ChoiceResolution::KnowYourPreyOption { options, .. } => {
            options.get(choice_index).map(ToString::to_string)
        }
        ChoiceResolution::SourceOpeningDieSelect { die_ids } => {
            if choice_index == 0 {
                Some("Skip".to_string())
            } else {
                die_ids.get(choice_index - 1).and_then(|die_id| {
                    state.source.dice.iter().find(|d| d.id.as_str() == die_id.as_str())
                        .map(|die| format!("Reroll {:?} die", die.color))
                })
            }
        }
        ChoiceResolution::PeacefulMomentConversion { option_map, .. } => {
            crate::effect_queue::describe_peaceful_moment_choice(option_map, choice_index, state, player_idx)
        }
        ChoiceResolution::MysteriousBoxUse { revealed_artifact_id } => Some(match choice_index {
            0 => format!("Use {} (basic)", revealed_artifact_id),
            1 => format!("Use {} (powered)", revealed_artifact_id),
            _ => format!("Skip {}", revealed_artifact_id),
        }),
        _ => None,
    }
}

// Test-only re-exports: private helper functions used directly in tests
#[cfg(test)]
use combat_actions::resolve_soul_harvester_crystals;
#[cfg(test)]
use skills_interactive::{init_master_of_chaos_if_needed, rotate_clockwise};
#[cfg(test)]
use sites::{queue_site_reward, promote_site_reward};


#[cfg(test)]
mod tests;
