//! Execution pipeline — `apply_legal_action()` dispatch.
//!
//! Takes a `LegalAction` and applies it to the game state, returning an
//! `ApplyResult` on success or `ApplyError` on failure. Every action from
//! `enumerate_legal_actions()` MUST succeed — the contract is CI-gated.

use mk_types::events::GameEvent;
use mk_types::legal_action::LegalAction;
use mk_types::state::GameState;

use crate::undo::UndoStack;

mod choices;
mod combat_actions;
pub(crate) mod combat_end;
mod conversions;
mod event_synthesis;
pub(crate) mod sites;
use crate::skills::{activation as skills, skills_interactive};
#[cfg(test)]
use crate::skills::skills_complex;
mod tactics;
mod turn_flow;
mod undo_policy;
mod units;

use event_synthesis::EventContext;
use undo_policy::UndoPolicy;

// Public re-exports (used outside this crate or as the module's public API)
pub use crate::modifiers::{
    expire_modifiers_round_end, expire_modifiers_turn_end, expire_modifiers_turn_start,
};
pub use event_synthesis::initial_events;
pub use sites::{effective_banner_id, try_negate_wound_with_fortitude};
pub use crate::select_enemy::apply_select_enemy_effects_pub;
pub use skills::{apply_power_of_pain_pub, push_passive_skill_modifiers};
pub(crate) use choices::on_skill_acquired;

// Crate-internal re-exports (used by other modules within this crate)
pub(crate) use choices::is_common_pool_skill_selectable_for_level_up;
pub(crate) use combat_end::{
    check_city_conquered_scenario_end, check_mines_liberation_scenario_end,
    final_turns_after_scenario_objective, sync_megapolis_conquest_state,
};
pub(crate) use conversions::can_disband_in_unit_maintenance;
pub(crate) use combat_actions::discard_non_wounds_from_hand;
pub(crate) use sites::{
    attach_mysterious_box_as_banner, is_unit_assigned_banner_artifact,
    mysterious_box_banner_eligible_units, try_negate_wound_with_fortitude_for_player,
};
pub(crate) use tactics::{
    assign_dummy_tactic, build_turn_start_tactic_pending, eligible_removable_tactics,
};
pub(crate) use units::{
    apply_recruitment_bonuses, attach_banner_of_command_from_play_area,
    maybe_offer_banner_of_command_assignment, remove_player_unit,
};
pub(crate) use turn_flow::{
    declare_rest_violation, end_turn_result_to_apply, validate_declare_rest,
};

// =============================================================================
// Error & result types
// =============================================================================

pub use crate::action_result::{ApplyError, ApplyResult, CheckedApplyError};

// =============================================================================
// Public API
// =============================================================================

/// Validate epoch and current legality before applying an untrusted action.
///
/// Intended for untrusted boundaries (`mk-server`). Internal simulation callers
/// (`mk-env`, `combat_search`, `commerce_search`, `mk-cli`) call
/// `apply_legal_action()` directly on freshly enumerated actions.
///
/// Any `Err` leaves `state`, `state.action_epoch`, and `undo_stack` untouched.
pub fn apply_checked_action(
    state: &mut GameState,
    undo_stack: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
    expected_epoch: u64,
) -> Result<ApplyResult, CheckedApplyError> {
    if state.action_epoch != expected_epoch {
        return Err(CheckedApplyError::StaleActionSet {
            expected: state.action_epoch,
            got: expected_epoch,
        });
    }

    let action_set =
        crate::legal_actions::enumerate_legal_actions_with_undo(state, player_idx, undo_stack);
    if !action_set.actions.contains(action) {
        return Err(CheckedApplyError::ActionNotLegal);
    }

    apply_legal_action(state, undo_stack, player_idx, action, expected_epoch).map_err(|err| {
        match err {
            ApplyError::StaleActionSet { expected, got } => {
                CheckedApplyError::StaleActionSet { expected, got }
            }
            ApplyError::InternalError(msg) => CheckedApplyError::InternalError(msg),
        }
    })
}

fn mana_curse_trigger_count(state: &GameState, player_idx: usize) -> usize {
    let player_id = &state.players[player_idx].id;
    state
        .active_modifiers
        .iter()
        .filter(|m| {
            matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::ManaCurse {
                    wounded_player_ids_this_turn,
                    ..
                } if wounded_player_ids_this_turn.contains(player_id)
            )
        })
        .count()
}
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
    if state.action_epoch != expected_epoch {
        return Err(ApplyError::StaleActionSet {
            expected: state.action_epoch,
            got: expected_epoch,
        });
    }

    let is_cross_player = !crate::legal_actions::is_active_player(state, player_idx);
    let policy = UndoPolicy::classify(state, player_idx, action, is_cross_player);

    if matches!(policy, UndoPolicy::Restore) {
        let player_id = state.players[player_idx].id.clone();
        let mut result = turn_flow::apply_undo(state, undo_stack)?;
        state.action_epoch += 1;
        result.events.push(GameEvent::Undone { player_id });
        return Ok(result);
    }

    let undo_tx = policy.begin(state, undo_stack);
    let event_ctx = EventContext::capture(state, player_idx, action);
    let pre_round_phase = state.round_phase;
    let pre_in_combat = state.combat.is_some();
    let pre_in_pvp = state.pvp_combat.is_some();
    let pre_curse_triggers = mana_curse_trigger_count(state, player_idx);
    let pre_deck_len = state.players[player_idx].deck.len();
    let pre_knocked_out = state.players[player_idx]
        .flags
        .contains(mk_types::state::PlayerFlags::KNOCKED_OUT);

    let mut result = match dispatch_action(state, undo_stack, player_idx, action) {
        Ok(result) => result,
        Err(err) => {
            undo_tx.rollback_err(undo_stack);
            return Err(err);
        }
    };

    // Custom pending actions may have several phases or install another pending
    // while resolving an inner effect. Preserve the outer sequence behind any
    // inner sequence and resume only when the current pending is finished.
    if is_custom_pending_action(action) {
        crate::effect_queue::continuation::resume_custom_pending(
            state,
            player_idx,
            Some(undo_stack),
        );
    }

    if !state.players[player_idx].pending.has_active()
        && state.players[player_idx].pending.continuation.is_empty()
    {
        state.players[player_idx]
            .flags
            .remove(mk_types::state::PlayerFlags::CARD_BOOST_COMBO_ACTIVE);
    }

    if state.pvp_combat.as_ref().is_some_and(|p| {
        p.phase == mk_types::enums::PvpCombatPhase::DefenderAttendance
    }) {
        crate::pvp::sync_defender_attendance_transitions(state);
    }

    if !pre_in_combat
        && !pre_in_pvp
        && state.cooperative_assault.is_none()
        && state.pending_volkare_coop.is_none()
        && state.pending_cooperative_assault_end_turn.is_none()
        && action_leaves_turn_start(action)
    {
        if let Some(ref mut moc) = state.players[player_idx].master_of_chaos_state {
            moc.free_rotate_available = false;
        }
    }

    if !is_cross_player
        && pre_round_phase == mk_types::enums::RoundPhase::PlayerTurns
        && state.round_phase == mk_types::enums::RoundPhase::PlayerTurns
        && !pre_in_combat
        && !pre_in_pvp
        && state.cooperative_assault.is_none()
        && state.pending_volkare_coop.is_none()
        && state.pending_cooperative_assault_end_turn.is_none()
        && !state.players[player_idx]
            .flags
            .contains(mk_types::state::PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
        && action_commits_turn(state, player_idx, action)
    {
        state.players[player_idx]
            .flags
            .insert(mk_types::state::PlayerFlags::HAS_LEFT_TURN_START);
    }

    if let Some(combat) = &mut state.combat {
        combat_actions::prune_defeated_attack_targets(combat);
    }

    // If a ManaCurse wound triggered during a mana spend whose internal helper did
    // not thread `UndoStack` (e.g. ActivateUnit, Crystallize, SealGraveyard) and it
    // drew hidden cards (Rush of Adrenaline) or newly knocked the player out
    // (discarding private hand), escalate to a checkpoint so the reveal cannot be undone.
    if mana_curse_trigger_count(state, player_idx) > pre_curse_triggers {
        let post_player = &state.players[player_idx];
        let drew_cards = post_player.deck.len() < pre_deck_len;
        let newly_knocked_out = !pre_knocked_out
            && post_player
                .flags
                .contains(mk_types::state::PlayerFlags::KNOCKED_OUT);
        if drew_cards || newly_knocked_out {
            undo_stack.set_checkpoint();
        }
    }

    undo_tx.finish_ok(undo_stack);
    event_ctx.finish(state, player_idx, action, &mut result);
    state.action_epoch += 1;

    Ok(result)
}

fn dispatch_action(
    state: &mut GameState,
    undo_stack: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Result<ApplyResult, ApplyError> {
    if state.players[player_idx].pending.active.is_none()
        && state.players[player_idx].has_immediate_spend_mana()
        && !crate::legal_actions::is_action_allowed_during_immediate_spend(
            state,
            player_idx,
            action,
        )
    {
        return Err(ApplyError::InternalError(format!(
            "{action:?}: must spend Invocation mana immediately"
        )));
    }

    // WHY: Validate action preconditions before Pursuit mutates move_points,
    // pursuing_enemies, or UndoStack. Unlike site actions, resting on a shared hex
    // is allowed when no eligible PvP target requires combat (e.g. co-op ally hex).
    let runs_pursuit_end_of_movement = match action {
        LegalAction::DeclareRest => {
            validate_declare_rest(state, player_idx)?;
            true
        }
        LegalAction::EnterSite => {
            crate::site_entry::plan_enter_site(state, player_idx)
                .map_err(|msg| ApplyError::InternalError(msg.into()))?;
            true
        }
        LegalAction::BeginInteraction => {
            crate::commerce::validate_begin_interaction(state, player_idx)
                .map_err(ApplyError::InternalError)?;
            true
        }
        LegalAction::BurnMonastery => {
            crate::site_entry::validate_burn_monastery(state, player_idx)
                .map_err(|msg| ApplyError::InternalError(msg.into()))?;
            true
        }
        LegalAction::PerformIncantation => {
            crate::site_entry::validate_perform_incantation(state, player_idx)
                .map_err(|msg| ApplyError::InternalError(msg.into()))?;
            true
        }
        LegalAction::PursueStragglers { target } => {
            crate::site_entry::validate_pursue_stragglers(state, player_idx, *target)
                .map_err(|msg| ApplyError::InternalError(msg.into()))?;
            true
        }
        LegalAction::AltarTribute { .. } => {
            if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
                return Err(ApplyError::InternalError(format!(
                    "{action:?}: cannot perform while sharing a non-exempt hex"
                )));
            }
            true
        }
        _ => false,
    };
    if runs_pursuit_end_of_movement {
        match crate::pursuit::resolve_pursuit_end_of_movement(
            state,
            player_idx,
            false,
            false,
            false,
            Some(Box::new(action.clone())),
        )
        .map_err(|e| ApplyError::InternalError(format!("Pursuit resolution failed: {:?}", e)))?
        {
            crate::pursuit::PursuitResolutionOutcome::Completed {
                entered_combat: true,
                ..
            }
            | crate::pursuit::PursuitResolutionOutcome::AwaitingMoveChoice { .. } => {
                return Ok(ApplyResult {
                    needs_reenumeration: true,
                    game_ended: false,
                    events: Vec::new(),
                });
            }
            crate::pursuit::PursuitResolutionOutcome::NotApplicable
            | crate::pursuit::PursuitResolutionOutcome::Completed {
                entered_combat: false,
                ..
            } => {}
        }
    }

    match action {
        LegalAction::SelectTactic { tactic_id } => {
            tactics::apply_select_tactic(state, player_idx, tactic_id)
        }
        LegalAction::RemoveTactic { tactic_id } => {
            tactics::apply_remove_tactic(state, player_idx, tactic_id)
        }
        LegalAction::PlayCardBasic { hand_index, .. } => {
            turn_flow::apply_play_card(state, player_idx, *hand_index, false, None, undo_stack)
        }
        LegalAction::PlayCardPowered {
            hand_index,
            mana_color,
            ..
        } => turn_flow::apply_play_card(
            state,
            player_idx,
            *hand_index,
            true,
            *mana_color,
            undo_stack,
        ),
        LegalAction::PlayCardSideways {
            hand_index,
            sideways_as,
            ..
        } => turn_flow::apply_play_card_sideways(state, player_idx, *hand_index, *sideways_as),
        LegalAction::Move { target, .. } => {
            turn_flow::apply_move(state, player_idx, *target, undo_stack)
        }
        LegalAction::UndergroundTravel { target, .. } => {
            crate::dungeon_lords::apply_underground_travel(state, player_idx, *target, undo_stack)
        }
        LegalAction::SelectSecretSiteHex { coord } => {
            crate::dungeon_lords::apply_select_secret_site_hex(state, player_idx, *coord)
        }
        LegalAction::ResolveHigherLevelDraft { action } => {
            crate::higher_level_draft::apply_higher_level_draft(state, player_idx, *action)
        }
        LegalAction::ResolveActionUpgrades { action } => {
            crate::action_upgrades::apply_action_upgrades(state, player_idx, *action)
        }
        LegalAction::ResolveInitialAaDraft { selection_index } => {
            crate::draft_at_start::apply_resolve_initial_aa_draft(
                state,
                player_idx,
                *selection_index,
            )
        }
        LegalAction::ResolveDraftedAaInsert { selection_index } => {
            crate::draft_at_start::apply_resolve_drafted_aa_insert(
                state,
                player_idx,
                *selection_index,
            )
        }
        LegalAction::Explore { target_center } => {
            turn_flow::apply_explore(state, player_idx, *target_center)
        }
        LegalAction::ChallengeRampaging { hex } => {
            turn_flow::apply_challenge_rampaging(state, player_idx, *hex)
        }
        LegalAction::AddRampagingHex { hex } => {
            turn_flow::apply_add_rampaging_hex(state, player_idx, *hex, undo_stack)
        }
        LegalAction::ConfirmRampagingChallenge => {
            turn_flow::apply_confirm_rampaging_challenge(state, player_idx, undo_stack)
        }
        LegalAction::DeclareBlock {
            enemy_instance_id,
            attack_index,
        } => combat_actions::apply_declare_block(
            state,
            player_idx,
            enemy_instance_id,
            *attack_index,
            undo_stack,
        ),
        LegalAction::ResolveChoice { choice_index } => {
            choices::apply_resolve_choice(state, player_idx, *choice_index, undo_stack)
        }
        LegalAction::ResolveDiscardForBonus {
            choice_index,
            discard_count,
        } => choices::resolve_choice_to_apply(
            crate::effect_queue::resolve_discard_for_bonus_with_undo(
                state,
                player_idx,
                *choice_index,
                *discard_count,
                Some(undo_stack),
            ),
        ),
        LegalAction::ResolveDecompose { hand_index } => choices::resolve_choice_to_apply(
            crate::effect_queue::resolve_decompose_with_undo(
                state,
                player_idx,
                *hand_index,
                Some(undo_stack),
            ),
        ),
        LegalAction::SpendMoveOnCumbersome { enemy_instance_id } => {
            combat_actions::apply_spend_move_on_cumbersome(state, player_idx, enemy_instance_id)
        }
        LegalAction::ResolveTacticDecision { data } => {
            tactics::apply_resolve_tactic_decision(state, player_idx, data)
        }
        LegalAction::ActivateTactic => tactics::apply_activate_tactic(state, player_idx),
        LegalAction::InitiateManaSearch => tactics::apply_initiate_mana_search(state, player_idx),
        LegalAction::BeginInteraction => sites::apply_begin_interaction(state, player_idx),
        LegalAction::BeginPeacefulMomentHealing => {
            crate::effect_queue::enter_peaceful_moment_conversion_with_undo(
                state,
                player_idx,
                Some(undo_stack),
            );
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::EnterSite => sites::apply_enter_site(state, player_idx, undo_stack),
        LegalAction::EnterMazePath { path } => {
            sites::apply_enter_maze_path(state, player_idx, *path)
        }
        LegalAction::AbandonMazeEntry => sites::apply_abandon_maze_entry(state, player_idx),
        LegalAction::InteractSite { healing } => {
            sites::apply_interact_site(state, player_idx, *healing)
        }
        LegalAction::HealUnitAtSite { unit_instance_id } => {
            sites::apply_heal_unit_at_site(state, player_idx, unit_instance_id)
        }
        LegalAction::SpendHealingOnHero => {
            sites::apply_spend_healing_on_hero(state, player_idx, undo_stack)
        }
        LegalAction::SpendHealingOnUnit { unit_instance_id } => {
            sites::apply_spend_healing_on_unit(state, player_idx, unit_instance_id)
        }
        LegalAction::PlunderSite => sites::apply_plunder_site(state, player_idx),
        LegalAction::EndMovement => {
            crate::pursuit::resolve_pursuit_end_of_movement(
                state,
                player_idx,
                false,
                false,
                false,
                None,
            )
            .map_err(|e| ApplyError::InternalError(format!("EndMovement failed: {:?}", e)))?;
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::ResolvePursuitMove { target } => {
            match crate::pursuit::apply_resolve_pursuit_move(state, player_idx, *target)
                .map_err(ApplyError::InternalError)?
            {
                crate::pursuit::PursuitMoveApplyOutcome::AwaitingNextChoice
                | crate::pursuit::PursuitMoveApplyOutcome::Done => Ok(ApplyResult {
                    needs_reenumeration: true,
                    game_ended: false,
                    events: Vec::new(),
                }),
                crate::pursuit::PursuitMoveApplyOutcome::ResumeEndTurn => {
                    let res = turn_flow::apply_end_turn(state, player_idx)?;
                    undo_stack.set_checkpoint();
                    Ok(res)
                }
                crate::pursuit::PursuitMoveApplyOutcome::DispatchDeferred(deferred) => {
                    let needs_checkpoint = matches!(
                        undo_policy::UndoPolicy::classify(state, player_idx, &deferred, false),
                        undo_policy::UndoPolicy::Checkpoint
                    );
                    let res = dispatch_action(state, undo_stack, player_idx, &deferred)?;
                    if needs_checkpoint {
                        undo_stack.set_checkpoint();
                    }
                    Ok(res)
                }
            }
        }
        LegalAction::ResolveVolkareAttack { decision } => {
            crate::volkare::apply_resolve_volkare_attack(state, player_idx, *decision)
        }
        LegalAction::ResolveGhostlyAttack { decision } => {
            crate::ghostly_attacks::apply_resolve_ghostly_attack(state, player_idx, *decision)
        }
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa,
            remove_middle_spell,
        } => choices::apply_resolve_control_over_offers(
            state,
            player_idx,
            *remove_middle_aa,
            *remove_middle_spell,
        ),
        LegalAction::InitiatePvp { target_player_id } => {
            crate::pvp::apply_initiate_pvp(state, player_idx, target_player_id)
        }
        LegalAction::ChoosePvpAttendance { attendance } => {
            crate::pvp::apply_choose_pvp_attendance(state, player_idx, *attendance)
        }
        LegalAction::AssignPvpDamageToHero => {
            crate::pvp::apply_assign_pvp_damage_to_hero(state, player_idx, undo_stack)
        }
        LegalAction::AssignPvpDamageToUnit { unit_instance_id } => {
            crate::pvp::apply_assign_pvp_damage_to_unit(state, player_idx, unit_instance_id)
        }
        LegalAction::StealPvpArtifact {
            card_id,
            location,
            unit_instance_id,
        } => crate::pvp::apply_steal_pvp_artifact(
            state,
            player_idx,
            card_id,
            *location,
            unit_instance_id.as_ref(),
        ),
        LegalAction::ForcePvpRetreat { destination, cost } => {
            crate::pvp::apply_force_pvp_retreat(state, player_idx, *destination, *cost)
        }
        LegalAction::RemoveMagicalSeal { row, mana_color } => {
            crate::fame::apply_remove_magical_seal(state, player_idx, *row, *mana_color)
        }
        LegalAction::ResolvePityWound { remove_wound } => {
            turn_flow::apply_resolve_pity_wound(state, player_idx, *remove_wound)
        }
        LegalAction::PickAuctionHero { hero } => {
            crate::hero_auction::apply_pick_auction_hero(state, player_idx, *hero)
        }
        LegalAction::BidHeroAuction { fame } => {
            crate::hero_auction::apply_bid_hero_auction(state, player_idx, *fame)
        }
        LegalAction::PassHeroAuction => {
            crate::hero_auction::apply_pass_hero_auction(state, player_idx)
        }
        LegalAction::SelectInteractiveCombatColor { color } => {
            combat_actions::apply_select_interactive_combat_color(state, player_idx, *color)
        }
        LegalAction::DeclinePlunder => sites::apply_decline_plunder(state, player_idx),
        LegalAction::SkipFreeExplore => turn_flow::apply_skip_free_explore(state, player_idx),
        LegalAction::ResolveGladeWound { choice } => {
            sites::apply_resolve_glade_wound(state, player_idx, choice, undo_stack)
        }
        LegalAction::RecruitUnit {
            unit_id,
            offer_index,
            influence_cost,
            use_bonds_of_loyalty,
            discount_reputation_penalty,
            mana_color,
        } => units::apply_recruit_unit(
            state,
            player_idx,
            crate::commerce::RecruitUnitRequest {
                unit_id,
                offer_index: *offer_index,
                influence_cost: *influence_cost,
                use_bonds_of_loyalty: *use_bonds_of_loyalty,
                discount_reputation_penalty: *discount_reputation_penalty,
                mana_color: *mana_color,
            },
        ),
        LegalAction::ActivateUnit {
            unit_instance_id,
            ability_index,
        } => units::apply_activate_unit(
            state,
            player_idx,
            unit_instance_id,
            *ability_index,
            undo_stack,
        ),
        LegalAction::AssignDamageToHero {
            enemy_index,
            attack_index,
        } => combat_actions::apply_assign_damage_to_hero(
            state,
            player_idx,
            *enemy_index,
            *attack_index,
            Some(undo_stack),
        ),
        LegalAction::AssignDamageToUnit {
            enemy_index,
            attack_index,
            unit_instance_id,
        } => combat_actions::apply_assign_damage_to_unit(
            state,
            player_idx,
            *enemy_index,
            *attack_index,
            unit_instance_id,
        ),
        LegalAction::ChooseLevelUpSkill {
            skill_index,
            from_common_pool,
        } => choices::apply_choose_level_up_skill(
            state,
            player_idx,
            *skill_index,
            *from_common_pool,
        ),
        LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id } => {
            choices::apply_choose_level_up_advanced_action(state, player_idx, advanced_action_id)
        }
        LegalAction::ResolveCardEndTurnEffect { decision } => {
            choices::apply_resolve_card_end_turn_effect(state, player_idx, *decision)
        }
        LegalAction::ResolveBannerProtection { remove_all } => {
            choices::apply_resolve_banner_protection(state, player_idx, *remove_all)
        }
        LegalAction::EndTurn => turn_flow::apply_end_turn(state, player_idx),
        LegalAction::DeclareRest => turn_flow::apply_declare_rest(state, player_idx),
        LegalAction::CompleteRest { discard_hand_index } => {
            turn_flow::apply_complete_rest(state, player_idx, *discard_hand_index)
        }
        LegalAction::ResolveAttack => {
            combat_actions::apply_resolve_attack(state, player_idx, undo_stack)
        }
        LegalAction::EndCombatPhase => {
            combat_actions::apply_end_combat_phase(state, player_idx, undo_stack)
        }
        LegalAction::UseSkill { skill_id } => {
            skills::apply_use_skill(state, player_idx, skill_id, undo_stack)
        }
        LegalAction::RotateMasterOfChaosFree => {
            skills_interactive::apply_rotate_master_of_chaos_free(state, player_idx)
        }
        LegalAction::ReturnInteractiveSkill { skill_id } => {
            skills_interactive::apply_return_interactive_skill(state, player_idx, skill_id)
        }
        LegalAction::FlipSkillBack { skill_id } => {
            skills::apply_flip_skill_back(state, player_idx, skill_id)
        }
        LegalAction::SubsetSelect { index } => {
            tactics::apply_subset_select(state, player_idx, *index, undo_stack)
        }
        LegalAction::SubsetConfirm => tactics::apply_subset_confirm(state, player_idx, undo_stack),
        LegalAction::AnnounceEndOfRound => turn_flow::apply_announce_end_of_round(state, player_idx),
        LegalAction::ForfeitTurn => turn_flow::apply_forfeit_turn(state, player_idx),
        LegalAction::UseFactionToken { token_id } => {
            crate::faction_tokens::apply_use_faction_token(state, player_idx, token_id, undo_stack)
        }
        LegalAction::DiscardFactionTokenForBonus { token_id, bonus } => {
            crate::faction_tokens::apply_discard_faction_token_for_bonus(
                state, player_idx, token_id, *bonus,
            )
        }
        LegalAction::Undo => unreachable!("LegalAction::Undo handled via UndoPolicy::Restore"),
        LegalAction::ResolveSourceOpeningReroll { reroll } => {
            skills_interactive::apply_resolve_source_opening_reroll(state, player_idx, *reroll)
        }
        LegalAction::ResolveTraining { selection_index } => choices::resolve_choice_to_apply(
            crate::effect_queue::apply_resolve_training(
                state,
                player_idx,
                *selection_index,
                undo_stack,
            ),
        ),
        LegalAction::ResolveBookOfWisdom { selection_index } => choices::resolve_choice_to_apply(
            crate::effect_queue::apply_resolve_book_of_wisdom(
                state,
                player_idx,
                *selection_index,
                undo_stack,
            ),
        ),
        LegalAction::ResolveTomeOfAllSpells { selection_index } => {
            choices::resolve_choice_to_apply(
                crate::effect_queue::apply_resolve_tome_of_all_spells(
                    state,
                    player_idx,
                    *selection_index,
                    undo_stack,
                ),
            )
        }
        LegalAction::ResolveCircletOfProficiency { selection_index } => {
            choices::apply_resolve_circlet_of_proficiency(
                state,
                player_idx,
                *selection_index,
                undo_stack,
            )
        }
        LegalAction::ResolveMaximalEffect { hand_index } => {
            choices::apply_resolve_maximal_effect(state, player_idx, *hand_index, undo_stack)
        }
        LegalAction::ResolveMeditation {
            selection_index,
            place_on_top,
        } => choices::resolve_choice_to_apply(crate::effect_queue::apply_resolve_meditation(
            state,
            player_idx,
            *selection_index,
            *place_on_top,
        )),
        LegalAction::MeditationDoneSelecting => choices::resolve_choice_to_apply(
            crate::effect_queue::apply_meditation_done_selecting(state, player_idx),
        ),
        LegalAction::ProposeCooperativeAssault {
            hex_coord,
            invited_player_idxs,
            distribution,
        } => {
            crate::cooperative_assault::apply_propose(
                state,
                player_idx,
                *hex_coord,
                invited_player_idxs,
                distribution,
            )?;
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::RespondToCooperativeProposal { accept } => {
            crate::cooperative_assault::apply_respond(state, player_idx, *accept)?;
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::CancelCooperativeProposal => {
            crate::cooperative_assault::apply_cancel(state, player_idx)?;
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::ProposeVolkareCoop {
            invited_player_idxs,
            distribution,
        } => {
            crate::volkare_coop::apply_propose_volkare_coop(
                state,
                player_idx,
                invited_player_idxs,
                distribution,
                undo_stack,
            )?;
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::RespondToVolkareCoop { accept } => {
            crate::volkare_coop::apply_respond_volkare_coop(state, player_idx, *accept)?;
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::CancelVolkareCoop => {
            crate::volkare_coop::apply_cancel_volkare_coop(state, player_idx)?;
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        LegalAction::DeclineVolkareCoopDefense => {
            let res =
                crate::volkare_coop::apply_decline_volkare_coop_defense(state, player_idx)?;
            end_turn_result_to_apply(Ok(res), state)
        }
        LegalAction::BuyArtifact => sites::apply_buy_artifact(state, player_idx),
        LegalAction::BuyCityAdvancedAction {
            card_id,
            offer_index,
        } => sites::apply_buy_city_advanced_action(state, player_idx, card_id, *offer_index),
        LegalAction::BuyCityAdvancedActionFromDeck => {
            sites::apply_buy_city_aa_from_deck(state, player_idx)
        }
        LegalAction::BuyLearningAdvancedAction {
            card_id,
            offer_index,
            destination,
        } => sites::apply_buy_learning_advanced_action(
            state,
            player_idx,
            card_id,
            *offer_index,
            *destination,
        ),
        LegalAction::AddEliteToOffer => sites::apply_add_elite_to_offer(state, player_idx),
        LegalAction::AddRegularUnitToOffer => {
            sites::apply_add_regular_unit_to_offer(state, player_idx)
        }
        LegalAction::PursueStragglers { target } => {
            sites::apply_pursue_stragglers(state, player_idx, *target)
        }
        LegalAction::SelectArtifact { card_id } => {
            sites::apply_select_artifact(state, player_idx, card_id, undo_stack)
        }
        LegalAction::BuySpell {
            card_id,
            offer_index,
            mana_color,
        } => sites::apply_buy_spell(state, player_idx, card_id, *offer_index, *mana_color),
        LegalAction::LearnAdvancedAction {
            card_id,
            offer_index,
        } => sites::apply_learn_advanced_action(state, player_idx, card_id, *offer_index),
        LegalAction::BurnMonastery => sites::apply_burn_monastery(state, player_idx),
        LegalAction::ActivateMagicalGlade { replace_player } => {
            sites::apply_activate_magical_glade(state, player_idx, replace_player.as_ref())
        }
        LegalAction::PerformIncantation => sites::apply_perform_incantation(state, player_idx),
        LegalAction::SelectReward {
            card_id, unit_id, ..
        } => sites::apply_select_reward(state, player_idx, card_id, unit_id.as_ref(), undo_stack),
        LegalAction::AltarTribute { mana_sources } => {
            sites::apply_altar_tribute(state, player_idx, mana_sources)
        }
        LegalAction::SealGraveyard { mana_source } => {
            sites::apply_seal_graveyard(state, player_idx, mana_source)
        }
        LegalAction::AssignBanner {
            hand_index,
            card_id,
            unit_instance_id,
        } => sites::apply_assign_banner(state, player_idx, *hand_index, card_id, unit_instance_id),
        LegalAction::UseBannerCourage { unit_instance_id } => {
            sites::apply_use_banner_courage(state, player_idx, unit_instance_id)
        }
        LegalAction::UseBannerFear {
            unit_instance_id,
            enemy_instance_id,
            attack_index,
        } => sites::apply_use_banner_fear(
            state,
            player_idx,
            unit_instance_id,
            enemy_instance_id,
            *attack_index,
        ),
        LegalAction::ConvertMoveToAttack {
            move_points,
            attack_type,
        } => conversions::apply_convert_move_to_attack(state, player_idx, *move_points, *attack_type),
        LegalAction::ConvertInfluenceToBlock {
            influence_points,
            element,
        } => conversions::apply_convert_influence_to_block(
            state,
            player_idx,
            *influence_points,
            *element,
        ),
        LegalAction::ApplyBlockBoost { element } => {
            conversions::apply_block_boost(state, player_idx, *element)
        }
        LegalAction::PayHeroesAssaultInfluence => {
            conversions::apply_pay_heroes_assault_influence(state, player_idx)
        }
        LegalAction::PayThugsDamageInfluence { unit_instance_id } => {
            conversions::apply_pay_thugs_damage_influence(state, player_idx, unit_instance_id)
        }
        LegalAction::ResolveUnitMaintenance {
            unit_instance_id,
            keep_unit,
            crystal_color,
            new_mana_token_color,
        } => conversions::apply_resolve_unit_maintenance(
            state,
            player_idx,
            unit_instance_id,
            *keep_unit,
            *crystal_color,
            *new_mana_token_color,
        ),
        LegalAction::ResolveHexCostReduction { coordinate } => {
            conversions::apply_resolve_hex_cost_reduction(state, player_idx, *coordinate)
        }
        LegalAction::ResolveTerrainCostReduction { terrain } => {
            conversions::apply_resolve_terrain_cost_reduction(state, player_idx, *terrain)
        }
        LegalAction::ResolveCrystalRollColor { color } => {
            sites::apply_resolve_crystal_roll_color(state, player_idx, *color, undo_stack)
        }
        LegalAction::ForfeitUnitReward => {
            sites::apply_forfeit_unit_reward(state, player_idx, undo_stack)
        }
        LegalAction::DisbandUnitForReward {
            unit_instance_id,
            reward_unit_id,
        } => sites::apply_disband_unit_for_reward(
            state,
            player_idx,
            unit_instance_id,
            reward_unit_id,
            undo_stack,
        ),
    }
}

fn action_leaves_turn_start(action: &LegalAction) -> bool {
    match action {
        LegalAction::PlayCardBasic { .. }
        | LegalAction::PlayCardPowered { .. }
        | LegalAction::PlayCardSideways { .. }
        | LegalAction::Move { .. }
        | LegalAction::Explore { .. }
        | LegalAction::ChallengeRampaging { .. }
        | LegalAction::BeginInteraction
        | LegalAction::BeginPeacefulMomentHealing
        | LegalAction::EnterSite
        | LegalAction::EnterMazePath { .. }
        | LegalAction::AbandonMazeEntry
        | LegalAction::InteractSite { .. }
        | LegalAction::HealUnitAtSite { .. }
        | LegalAction::SpendHealingOnHero
        | LegalAction::SpendHealingOnUnit { .. }
        | LegalAction::RecruitUnit { .. }
        | LegalAction::ActivateUnit { .. }
        | LegalAction::AssignBanner { .. }
        | LegalAction::DeclareRest
        | LegalAction::CompleteRest { .. }
        | LegalAction::UseSkill { .. }
        | LegalAction::FlipSkillBack { .. }
        | LegalAction::RotateMasterOfChaosFree
        | LegalAction::AnnounceEndOfRound
        | LegalAction::ProposeCooperativeAssault { .. }
        | LegalAction::ProposeVolkareCoop { .. }
        | LegalAction::BuySpell { .. }
        | LegalAction::LearnAdvancedAction { .. }
        | LegalAction::BurnMonastery
        | LegalAction::ActivateMagicalGlade { .. }
        | LegalAction::PerformIncantation
        | LegalAction::PursueStragglers { .. }
        | LegalAction::AltarTribute { .. }
        | LegalAction::SealGraveyard { .. }
        | LegalAction::BuyArtifact
        | LegalAction::BuyCityAdvancedAction { .. }
        | LegalAction::BuyCityAdvancedActionFromDeck
        | LegalAction::BuyLearningAdvancedAction { .. }
        | LegalAction::AddEliteToOffer
        | LegalAction::AddRegularUnitToOffer
        | LegalAction::UseFactionToken { .. }
        | LegalAction::DiscardFactionTokenForBonus { .. } => true,

        LegalAction::SelectTactic { .. }
        | LegalAction::RemoveTactic { .. }
        | LegalAction::ActivateTactic
        | LegalAction::InitiateManaSearch
        | LegalAction::ResolveTacticDecision { .. }
        | LegalAction::SubsetSelect { .. }
        | LegalAction::SubsetConfirm
        | LegalAction::PlunderSite
        | LegalAction::DeclinePlunder
        | LegalAction::SkipFreeExplore
        | LegalAction::UseBannerCourage { .. }
        | LegalAction::ReturnInteractiveSkill { .. }
        | LegalAction::RespondToCooperativeProposal { .. }
        | LegalAction::CancelCooperativeProposal
        | LegalAction::RespondToVolkareCoop { .. }
        | LegalAction::CancelVolkareCoop
        | LegalAction::DeclineVolkareCoopDefense
        | LegalAction::EndMovement
        | LegalAction::ResolvePursuitMove { .. }
        | LegalAction::UndergroundTravel { .. }
        | LegalAction::SelectSecretSiteHex { .. }
        | LegalAction::ResolveHigherLevelDraft { .. }
        | LegalAction::ResolveActionUpgrades { .. }
        | LegalAction::ResolveInitialAaDraft { .. }
        | LegalAction::ResolveDraftedAaInsert { .. }
        | LegalAction::ResolveVolkareAttack { .. }
        | LegalAction::ResolveGhostlyAttack { .. }
        | LegalAction::EndTurn
        | LegalAction::ForfeitTurn
        | LegalAction::Undo
        | LegalAction::DeclareBlock { .. }
        | LegalAction::SpendMoveOnCumbersome { .. }
        | LegalAction::AssignDamageToHero { .. }
        | LegalAction::AssignDamageToUnit { .. }
        | LegalAction::UseBannerFear { .. }
        | LegalAction::ConvertMoveToAttack { .. }
        | LegalAction::ConvertInfluenceToBlock { .. }
        | LegalAction::ApplyBlockBoost { .. }
        | LegalAction::PayHeroesAssaultInfluence
        | LegalAction::PayThugsDamageInfluence { .. }
        | LegalAction::ResolveAttack
        | LegalAction::EndCombatPhase
        | LegalAction::ResolveChoice { .. }
        | LegalAction::ResolveDiscardForBonus { .. }
        | LegalAction::ResolveDecompose { .. }
        | LegalAction::ChooseLevelUpSkill { .. }
        | LegalAction::ChooseLevelUpAdvancedAction { .. }
        | LegalAction::ResolveCardEndTurnEffect { .. }
        | LegalAction::ResolveBannerProtection { .. }
        | LegalAction::ResolveSourceOpeningReroll { .. }
        | LegalAction::ResolveTraining { .. }
        | LegalAction::ResolveBookOfWisdom { .. }
        | LegalAction::ResolveTomeOfAllSpells { .. }
        | LegalAction::ResolveCircletOfProficiency { .. }
        | LegalAction::ResolveMaximalEffect { .. }
        | LegalAction::ResolveMeditation { .. }
        | LegalAction::MeditationDoneSelecting
        | LegalAction::SelectReward { .. }
        | LegalAction::ResolveUnitMaintenance { .. }
        | LegalAction::ResolveHexCostReduction { .. }
        | LegalAction::ResolveTerrainCostReduction { .. }
        | LegalAction::ResolveCrystalRollColor { .. }
        | LegalAction::SelectArtifact { .. }
        | LegalAction::ForfeitUnitReward
        | LegalAction::DisbandUnitForReward { .. }
        | LegalAction::AddRampagingHex { .. }
        | LegalAction::ConfirmRampagingChallenge
        | LegalAction::ResolveControlOverOffers { .. }
        | LegalAction::ResolveGladeWound { .. }
        | LegalAction::ChoosePvpAttendance { .. }
        | LegalAction::AssignPvpDamageToHero
        | LegalAction::AssignPvpDamageToUnit { .. }
        | LegalAction::StealPvpArtifact { .. }
        | LegalAction::ForcePvpRetreat { .. }
        | LegalAction::RemoveMagicalSeal { .. }
        | LegalAction::ResolvePityWound { .. }
        | LegalAction::PickAuctionHero { .. }
        | LegalAction::BidHeroAuction { .. }
        | LegalAction::PassHeroAuction
        | LegalAction::SelectInteractiveCombatColor { .. } => false,
        LegalAction::InitiatePvp { .. } => true,
    }
}

/// Compile-time exhaustive classifier for whether an action commits the active player
/// to taking their turn (closing the Rulebook §1e / §3 start-of-turn window for
/// `AnnounceEndOfRound`).
///
/// WHY: Kept separate from `action_leaves_turn_start` (Master of Chaos free-rotate
/// window) because Rulebook §1e allows Motivation skills, Midnight Meditation, and
/// cooperative proposals before announcing End of Round, while `AnnounceEndOfRound`
/// itself must clear Master of Chaos's free-rotate flag without leaking
/// `HAS_LEFT_TURN_START` across a round boundary.
fn action_commits_turn(state: &GameState, player_idx: usize, action: &LegalAction) -> bool {
    match action {
        LegalAction::PlayCardBasic { .. }
        | LegalAction::PlayCardPowered { .. }
        | LegalAction::PlayCardSideways { .. }
        | LegalAction::Move { .. }
        | LegalAction::UndergroundTravel { .. }
        | LegalAction::Explore { .. }
        | LegalAction::ChallengeRampaging { .. }
        | LegalAction::EndMovement
        | LegalAction::BeginInteraction
        | LegalAction::BeginPeacefulMomentHealing
        | LegalAction::EnterSite
        | LegalAction::EnterMazePath { .. }
        | LegalAction::AbandonMazeEntry
        | LegalAction::InteractSite { .. }
        | LegalAction::HealUnitAtSite { .. }
        | LegalAction::SpendHealingOnHero
        | LegalAction::SpendHealingOnUnit { .. }
        | LegalAction::RecruitUnit { .. }
        | LegalAction::ActivateUnit { .. }
        | LegalAction::AssignBanner { .. }
        | LegalAction::UseBannerCourage { .. }
        | LegalAction::DeclareRest
        | LegalAction::CompleteRest { .. }
        | LegalAction::FlipSkillBack { .. }
        | LegalAction::RotateMasterOfChaosFree
        | LegalAction::ReturnInteractiveSkill { .. }
        | LegalAction::BuySpell { .. }
        | LegalAction::LearnAdvancedAction { .. }
        | LegalAction::BurnMonastery
        | LegalAction::ActivateMagicalGlade { .. }
        | LegalAction::PerformIncantation
        | LegalAction::PursueStragglers { .. }
        | LegalAction::AltarTribute { .. }
        | LegalAction::SealGraveyard { .. }
        | LegalAction::BuyArtifact
        | LegalAction::BuyCityAdvancedAction { .. }
        | LegalAction::BuyCityAdvancedActionFromDeck
        | LegalAction::BuyLearningAdvancedAction { .. }
        | LegalAction::AddEliteToOffer
        | LegalAction::AddRegularUnitToOffer
        | LegalAction::UseFactionToken { .. }
        | LegalAction::DiscardFactionTokenForBonus { .. }
        | LegalAction::RemoveMagicalSeal { .. }
        | LegalAction::InitiateManaSearch
        | LegalAction::InitiatePvp { .. } => true,

        LegalAction::UseSkill { skill_id } => {
            !mk_data::skills::is_motivation_skill(skill_id.as_str())
        }
        LegalAction::ActivateTactic => {
            state.players[player_idx]
                .selected_tactic
                .as_ref()
                .map(|t| t.as_str())
                == Some(mk_data::tactics::TACTIC_THE_RIGHT_MOMENT)
        }

        LegalAction::SelectTactic { .. }
        | LegalAction::RemoveTactic { .. }
        | LegalAction::ResolveTacticDecision { .. }
        | LegalAction::SubsetSelect { .. }
        | LegalAction::SubsetConfirm
        | LegalAction::PlunderSite
        | LegalAction::DeclinePlunder
        | LegalAction::SkipFreeExplore
        | LegalAction::ProposeCooperativeAssault { .. }
        | LegalAction::RespondToCooperativeProposal { .. }
        | LegalAction::CancelCooperativeProposal
        | LegalAction::ProposeVolkareCoop { .. }
        | LegalAction::RespondToVolkareCoop { .. }
        | LegalAction::CancelVolkareCoop
        | LegalAction::DeclineVolkareCoopDefense
        | LegalAction::AnnounceEndOfRound
        | LegalAction::EndTurn
        | LegalAction::ForfeitTurn
        | LegalAction::Undo
        | LegalAction::ResolvePursuitMove { .. }
        | LegalAction::SelectSecretSiteHex { .. }
        | LegalAction::ResolveHigherLevelDraft { .. }
        | LegalAction::ResolveActionUpgrades { .. }
        | LegalAction::ResolveInitialAaDraft { .. }
        | LegalAction::ResolveDraftedAaInsert { .. }
        | LegalAction::ResolveVolkareAttack { .. }
        | LegalAction::ResolveGhostlyAttack { .. }
        | LegalAction::DeclareBlock { .. }
        | LegalAction::SpendMoveOnCumbersome { .. }
        | LegalAction::AssignDamageToHero { .. }
        | LegalAction::AssignDamageToUnit { .. }
        | LegalAction::UseBannerFear { .. }
        | LegalAction::ConvertMoveToAttack { .. }
        | LegalAction::ConvertInfluenceToBlock { .. }
        | LegalAction::ApplyBlockBoost { .. }
        | LegalAction::PayHeroesAssaultInfluence
        | LegalAction::PayThugsDamageInfluence { .. }
        | LegalAction::ResolveAttack
        | LegalAction::EndCombatPhase
        | LegalAction::ResolveChoice { .. }
        | LegalAction::ResolveDiscardForBonus { .. }
        | LegalAction::ResolveDecompose { .. }
        | LegalAction::ChooseLevelUpSkill { .. }
        | LegalAction::ChooseLevelUpAdvancedAction { .. }
        | LegalAction::ResolveCardEndTurnEffect { .. }
        | LegalAction::ResolveBannerProtection { .. }
        | LegalAction::ResolveSourceOpeningReroll { .. }
        | LegalAction::ResolveTraining { .. }
        | LegalAction::ResolveBookOfWisdom { .. }
        | LegalAction::ResolveTomeOfAllSpells { .. }
        | LegalAction::ResolveCircletOfProficiency { .. }
        | LegalAction::ResolveMaximalEffect { .. }
        | LegalAction::ResolveMeditation { .. }
        | LegalAction::MeditationDoneSelecting
        | LegalAction::SelectReward { .. }
        | LegalAction::ResolveUnitMaintenance { .. }
        | LegalAction::ResolveHexCostReduction { .. }
        | LegalAction::ResolveTerrainCostReduction { .. }
        | LegalAction::ResolveCrystalRollColor { .. }
        | LegalAction::SelectArtifact { .. }
        | LegalAction::ForfeitUnitReward
        | LegalAction::DisbandUnitForReward { .. }
        | LegalAction::AddRampagingHex { .. }
        | LegalAction::ConfirmRampagingChallenge
        | LegalAction::ResolveControlOverOffers { .. }
        | LegalAction::ResolveGladeWound { .. }
        | LegalAction::ChoosePvpAttendance { .. }
        | LegalAction::AssignPvpDamageToHero
        | LegalAction::AssignPvpDamageToUnit { .. }
        | LegalAction::StealPvpArtifact { .. }
        | LegalAction::ForcePvpRetreat { .. }
        | LegalAction::ResolvePityWound { .. }
        | LegalAction::PickAuctionHero { .. }
        | LegalAction::BidHeroAuction { .. }
        | LegalAction::PassHeroAuction
        | LegalAction::SelectInteractiveCombatColor { .. } => false,
    }
}

fn is_custom_pending_action(action: &LegalAction) -> bool {
    matches!(
        action,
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
    )
}

// =============================================================================
// Tests
// =============================================================================

// Test-only re-exports: private helper functions used directly in tests
#[cfg(test)]
use combat_actions::resolve_soul_harvester_crystals;
#[cfg(test)]
use skills_interactive::{init_master_of_chaos_if_needed, rotate_clockwise};
#[cfg(test)]
use sites::{promote_site_reward, queue_site_reward};

pub(crate) use combat_end::{conquer_non_city_site, settle_faction_leader};
pub(crate) use sites::defer_combat_reward;

#[cfg(test)]
mod tests;
