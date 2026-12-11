//! Execution pipeline — `apply_legal_action()` dispatch.
//!
//! Takes a `LegalAction` and applies it to the game state, returning an
//! `ApplyResult` on success or `ApplyError` on failure. Every action from
//! `enumerate_legal_actions()` MUST succeed — the contract is CI-gated.

use mk_types::events::GameEvent;
use mk_types::legal_action::LegalAction;
use mk_types::state::*;

use crate::undo::UndoStack;

mod choices;
mod combat_actions;
mod combat_end;
mod conversions;
mod event_synthesis;
mod sites;
use crate::skills::{activation as skills, skills_interactive};
#[cfg(test)]
use crate::skills::skills_complex;
mod tactics;
mod turn_flow;
mod units;

use event_synthesis::EventContext;

// Public re-exports (used outside this crate or as the module's public API)
pub use crate::modifiers::{
    expire_modifiers_round_end, expire_modifiers_turn_end, expire_modifiers_turn_start,
};
pub use event_synthesis::initial_events;
pub use sites::try_negate_wound_with_fortitude;
pub use crate::select_enemy::apply_select_enemy_effects_pub;
pub(crate) use units::{apply_attack_with_modifiers, execute_unit_ability, UnitAbilityActor};
pub use skills::{apply_power_of_pain_pub, push_passive_skill_modifiers};

// Crate-internal re-exports (used by other modules within this crate)
pub(crate) use conversions::{effective_influence_to_block_cost, effective_move_to_attack_cost};
pub(crate) use turn_flow::end_turn_result_to_apply;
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
/// (`mk-env`, `mk-adapter`, `combat_search`, `commerce_search`, `mk-cli`) call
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

    // Short-circuit Undo before snapshotting event deltas so Undo emits only [GameEvent::Undone].
    if matches!(action, LegalAction::Undo) {
        let player_id = state.players[player_idx].id.clone();
        let mut result = turn_flow::apply_undo(state, undo_stack)?;
        state.action_epoch += 1;
        result.events.push(GameEvent::Undone { player_id });
        return Ok(result);
    }

    let is_cross_player_action = !crate::legal_actions::is_active_player(state, player_idx);
    let event_ctx = EventContext::capture(state, player_idx, action);

    let mut result = match action {
        LegalAction::SelectTactic { tactic_id } => {
            // Irreversible: set checkpoint
            undo_stack.set_checkpoint();
            tactics::apply_select_tactic(state, player_idx, tactic_id)?
        }

        LegalAction::PlayCardBasic { hand_index, .. } => {
            turn_flow::apply_play_card(state, player_idx, *hand_index, false, None, undo_stack)?
        }

        LegalAction::PlayCardPowered {
            hand_index,
            mana_color,
            ..
        } => {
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
            // Reversible: handler saves snapshot only after validation succeeds
            combat_actions::apply_declare_block(
                state,
                player_idx,
                enemy_instance_id,
                *attack_index,
                undo_stack,
            )?
        }

        LegalAction::ResolveChoice { choice_index } => {
            // Undo recording is handled in apply_resolve_choice so validated variants
            // (UnitAbilityChoice, SelectCombatEnemy, DeepMineChoice) avoid mutating
            // undo history on rejected choices.
            choices::apply_resolve_choice(
                state,
                player_idx,
                *choice_index,
                is_cross_player_action,
                undo_stack,
            )?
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
            let player_id = state.players[player_idx].id.clone();
            let site_type = state.players[player_idx]
                .position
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
                        player_id,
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
            sites::apply_enter_site(state, player_idx)?
        }

        LegalAction::InteractSite { healing } => {
            // Irreversible: handler sets checkpoint only after validation succeeds
            sites::apply_interact_site(state, player_idx, *healing, undo_stack)?
        }

        LegalAction::HealUnitAtSite { unit_instance_id } => {
            // Reversible: handler saves snapshot only after validation succeeds
            sites::apply_heal_unit_at_site(state, player_idx, unit_instance_id, undo_stack)?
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
            units::apply_activate_unit(
                state,
                player_idx,
                unit_instance_id,
                *ability_index,
                undo_stack,
            )?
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
            turn_flow::apply_end_turn(state, player_idx)?
        }

        LegalAction::DeclareRest => {
            // Reversible: save snapshot
            undo_stack.save(state);
            turn_flow::apply_declare_rest(state, player_idx)
        }

        LegalAction::CompleteRest { discard_hand_index } => {
            // Reversible: save snapshot (no RNG involved).
            undo_stack.save(state);
            turn_flow::apply_complete_rest(state, player_idx, *discard_hand_index)?
        }

        LegalAction::ResolveAttack => {
            // Reversible: handler saves snapshot only after validation succeeds
            combat_actions::apply_resolve_attack(state, player_idx, undo_stack)?
        }

        LegalAction::EndCombatPhase => {
            if crate::cooperative_assault::cooperative_damage_assignee(state).is_some() {
                return Err(ApplyError::InternalError(
                    "EndCombatPhase: cooperative damage still unresolved".into(),
                ));
            }
            // Undo snapshot/checkpoint handled per phase after combat validation
            combat_actions::apply_end_combat_phase(state, player_idx, undo_stack)?
        }

        LegalAction::UseSkill { skill_id } => {
            // Reversible unless skill reveals hidden info or consumes RNG
            undo_stack.save(state);
            skills::apply_use_skill(state, player_idx, skill_id, undo_stack)?
        }

        LegalAction::ReturnInteractiveSkill { skill_id } => {
            // Irreversible: cross-player turn boundary action must not be rolled back by active player's undo.
            undo_stack.set_checkpoint();
            skills_interactive::apply_return_interactive_skill(state, player_idx, skill_id)?
        }

        LegalAction::SubsetSelect { index } => {
            // Lazy creation: save undo when creating SubsetSelectionState from combat context
            let is_first_select = state.players[player_idx].pending.active.is_none();
            if is_first_select {
                undo_stack.save(state);
            }
            // No undo save for subsequent selects (only mutates pending.active.selected)
            tactics::apply_subset_select(state, player_idx, *index, undo_stack)?
        }

        LegalAction::SubsetConfirm => {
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
            turn_flow::apply_forfeit_turn(state, player_idx)?
        }

        LegalAction::Undo => unreachable!("LegalAction::Undo short-circuited before dispatch"),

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
            sites::apply_buy_spell(
                state,
                player_idx,
                card_id,
                *offer_index,
                *mana_color,
                undo_stack,
            )?
        }

        LegalAction::LearnAdvancedAction {
            card_id,
            offer_index,
        } => {
            // Reversible: handler saves snapshot only after validation succeeds
            sites::apply_learn_advanced_action(
                state,
                player_idx,
                card_id,
                *offer_index,
                undo_stack,
            )?
        }

        LegalAction::BurnMonastery => {
            // Irreversible: RNG consumed for enemy draw
            undo_stack.set_checkpoint();
            sites::apply_burn_monastery(state, player_idx)?
        }

        LegalAction::SelectReward { card_id, unit_id, .. } => {
            // Irreversible: modifies offers
            undo_stack.set_checkpoint();
            sites::apply_select_reward(state, player_idx, card_id, unit_id.as_ref())?
        }

        LegalAction::AltarTribute { mana_sources } => {
            sites::apply_altar_tribute(state, player_idx, mana_sources, undo_stack)?
        }

        LegalAction::AssignBanner {
            hand_index,
            card_id,
            unit_instance_id,
        } => {
            sites::apply_assign_banner(
                state,
                player_idx,
                *hand_index,
                card_id,
                unit_instance_id,
                undo_stack,
            )?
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
            conversions::apply_resolve_hex_cost_reduction(state, undo_stack, player_idx, *coordinate)?
        }

        LegalAction::ResolveTerrainCostReduction { terrain } => {
            conversions::apply_resolve_terrain_cost_reduction(state, undo_stack, player_idx, *terrain)?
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
            sites::apply_disband_unit_for_reward(
                state,
                player_idx,
                unit_instance_id,
                reward_unit_id,
                undo_stack,
            )?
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

    event_ctx.finish(state, player_idx, action, &mut result);

    // Increment epoch after every action
    state.action_epoch += 1;

    Ok(result)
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
use sites::{queue_site_reward, promote_site_reward};


#[cfg(test)]
mod tests;
