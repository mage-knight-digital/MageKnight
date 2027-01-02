//! Unified legal action enumeration.
//!
//! `enumerate_legal_actions()` produces a deterministic `LegalActionSet` — every
//! action in the set is guaranteed executable by `apply_legal_action()`.
//!
//! The enumeration order is deterministic (stable across calls for identical state):
//! 1. SelectTactic (by tactic_id lexicographic)
//! 2. PlayCardBasic (by hand_index)
//! 3. PlayCardPowered (by hand_index)
//! 4. PlayCardSideways (by hand_index, then sideways_as discriminant)
//! 5. Move (by (target.q, target.r) lexicographic)
//! 6. Explore (by HexDirection discriminant — NE, E, SE, SW, W, NW)
//! 7. ResolveChoice (by choice_index)
//! 8. EndCombatPhase
//! 9. EndTurn
//! 10. DeclareRest
//! 11. CompleteRest
//! 12. Undo

pub(crate) mod cards;
pub mod combat;
mod cooperative;
pub mod explore;
mod faction_tokens;
mod immediate_mana;
mod movement;
mod pending;
mod returnable_skills;
pub(crate) mod sites;
mod skills;
mod tactics;
pub(crate) mod turn_options;
pub(crate) mod units;
pub(crate) mod utils;

#[cfg(test)]
mod tests;

use mk_data::tactics::TACTIC_THE_RIGHT_MOMENT;
use mk_types::enums::*;
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::state::*;

use crate::undo::UndoStack;

pub(crate) use self::immediate_mana::is_action_allowed_during_immediate_spend;
pub(crate) use self::turn_options::{
    can_activate_midnight_meditation, validate_announce_end_of_round,
};

use self::cards::{enumerate_combat_cards, enumerate_normal_cards};
use self::combat::{
    enumerate_attack_declarations, enumerate_banner_fear,
    enumerate_block_boost, enumerate_block_declarations, enumerate_conversion_actions,
    enumerate_cumbersome_actions, enumerate_damage_assignments,
    enumerate_heroes_assault_payment, enumerate_resolve_attack,
    enumerate_thugs_damage_payment,
};
use self::explore::enumerate_explores;
use self::movement::{enumerate_challenges, enumerate_moves};
use self::pending::enumerate_pending;
use self::sites::{enumerate_incantation_action, enumerate_site_actions};
use self::tactics::enumerate_tactics;
use self::turn_options::enumerate_turn_options;
use self::returnable_skills::enumerate_returnable_skills;
use self::skills::{enumerate_skill_activations, enumerate_skill_flip_backs};
use self::units::{enumerate_healing_pool_actions, enumerate_unit_actions, enumerate_unit_activations};

/// Enumerate all legal actions for the given player.
///
/// Returns a `LegalActionSet` with deterministic ordering. Every action in the
/// set is guaranteed to succeed when passed to `apply_legal_action()`.
pub fn enumerate_legal_actions(state: &GameState, player_idx: usize) -> LegalActionSet {
    enumerate_legal_actions_with_undo(state, player_idx, &UndoStack::new())
}

/// Enumerate legal actions, taking undo availability into account.
pub fn enumerate_legal_actions_with_undo(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
) -> LegalActionSet {
    let epoch = state.action_epoch;
    let mut actions = Vec::new();

    // Guard: player exists.
    if player_idx >= state.players.len() {
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Guard: game phase.
    if state.game_ended {
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }
    if state.phase == GamePhase::Setup {
        crate::hero_auction::enumerate_auction_actions(state, player_idx, &mut actions);
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }
    if state.phase != GamePhase::Round {
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Initial level-up rewards also take priority over the first tactic.
    // Start-of-turn tactic pendings (ManaSteal, Preparation, Rethink) wait until
    // that player's own turn. Any other active pending on a player (such as an
    // out-of-turn interactive skill return choice) must be resolved by its owner
    // before other players continue, including cooperative assault proposals.
    if let Some(pending_idx) = immediate_blocking_pending_player_idx(state) {
        if pending_idx == player_idx {
            let active = state.players[player_idx]
                .pending
                .active
                .as_ref()
                .expect("verified present by immediate_blocking_pending_player_idx");
            let empty_undo = UndoStack::new();
            let effective_undo = if is_active_player(state, player_idx) {
                undo
            } else {
                &empty_undo
            };
            enumerate_pending(active, state, player_idx, effective_undo, &mut actions);
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Modal cooperative assault proposal gate during PlayerTurns:
    // Unresponded invitees respond, proposer cancels (or undoes while reversible),
    // and all other players wait until the proposal resolves.
    if let Some(proposal_actions) =
        cooperative::enumerate_pending_cooperative_assault(state, player_idx, undo)
    {
        return LegalActionSet {
            epoch,
            player_idx,
            actions: proposal_actions,
        };
    }

    // Modal Volkare cooperative gate (Defense Proposing & Assault/Defense AwaitingResponses).
    if let Some(volkare_coop_actions) =
        cooperative::enumerate_pending_volkare_coop(state, player_idx, undo)
    {
        return LegalActionSet {
            epoch,
            player_idx,
            actions: volkare_coop_actions,
        };
    }

    // Interactive Combat (`#488`): overseer must secretly select a spare mana die color
    // before the fighting player can take any action (including Undo).
    if let Some(overseer_id) = interactive_combat_overseer_player_id(state) {
        if state.players[player_idx].id == *overseer_id {
            for &color in &ALL_MANA_COLORS {
                actions.push(LegalAction::SelectInteractiveCombatColor { color });
            }
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Active PvP combat gates normal turn and out-of-turn actions.
    if let Some(ref pvp) = state.pvp_combat {
        match pvp.phase {
            PvpCombatPhase::DefenderAttendance => {
                if player_idx == pvp.defender_idx {
                    let defender = &state.players[player_idx];
                    if let Some(ref active) = defender.pending.active {
                        let empty_undo = UndoStack::new();
                        enumerate_pending(active, state, player_idx, &empty_undo, &mut actions);
                    } else {
                        returnable_skills::enumerate_returnable_skills(
                            state,
                            player_idx,
                            &mut actions,
                        );
                        skills::enumerate_motivation_skills(state, player_idx, &mut actions);
                        if pvp.defender_attendance.is_none()
                            && turn_options::can_activate_midnight_meditation(defender)
                        {
                            actions.push(LegalAction::ActivateTactic);
                        }
                        if turn_options::can_initiate_mana_search(state, player_idx) {
                            actions.push(LegalAction::InitiateManaSearch);
                        }
                    }
                    if pvp.defender_attendance.is_none() {
                        if crate::pvp::defender_can_fully_attend(defender) {
                            actions.push(LegalAction::ChoosePvpAttendance {
                                attendance: PvpDefenderAttendance::Full,
                            });
                        }
                        actions.push(LegalAction::ChoosePvpAttendance {
                            attendance: PvpDefenderAttendance::Partial,
                        });
                    }
                }
            }
            PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee => {
                if pvp.sub_phase == PvpSubPhase::AssignDamage {
                    crate::pvp::enumerate_pvp_assign_damage(state, player_idx, undo, &mut actions);
                } else if crate::pvp::is_pvp_active_player(state, player_idx)
                    && matches!(pvp.sub_phase, PvpSubPhase::Attack | PvpSubPhase::Block)
                {
                    let combat_phase = crate::pvp::pvp_phase_as_combat_phase(pvp)
                        .expect("RangedSiege/Melee Attack/Block maps to CombatPhase");
                    enumerate_combat_cards(state, player_idx, combat_phase, &mut actions);
                    enumerate_unit_activations(state, player_idx, &mut actions);
                    enumerate_skill_activations(state, player_idx, &mut actions);
                    enumerate_returnable_skills(state, player_idx, &mut actions);
                    if pvp.sub_phase == PvpSubPhase::Block {
                        enumerate_block_boost(state, player_idx, &mut actions);
                        enumerate_banner_fear(state, player_idx, &mut actions);
                    }
                    enumerate_conversion_actions(state, player_idx, &mut actions);
                    if can_activate_tactic_in_combat(state, player_idx) {
                        actions.push(LegalAction::ActivateTactic);
                    }
                    if pvp.sub_phase == PvpSubPhase::Attack
                        && crate::pvp::pvp_eligible_attack_elements(state, pvp, player_idx).total()
                            > 0
                    {
                        actions.push(LegalAction::ResolveAttack);
                    }
                    actions.push(LegalAction::EndCombatPhase);
                    if is_active_player(state, player_idx) && undo.can_undo() {
                        actions.push(LegalAction::Undo);
                    }
                    if state.players[player_idx].has_immediate_spend_mana() {
                        immediate_mana::retain_immediate_spend_actions(
                            state,
                            player_idx,
                            &mut actions,
                        );
                    }
                }
            }
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Out-of-turn interactive skill returns: non-active players can return skills (outside AssignDamage),
    // except while any player is inside an atomic immediate-spend mana window.
    if !is_active_player(state, player_idx) {
        if state.round_phase == RoundPhase::PlayerTurns
            && !state.players.iter().any(PlayerState::has_immediate_spend_mana)
            && state
                .combat
                .as_ref()
                .is_none_or(|c| c.phase != CombatPhase::AssignDamage)
        {
            returnable_skills::enumerate_returnable_skills(state, player_idx, &mut actions);
            if !actions.is_empty() {
                return LegalActionSet {
                    epoch,
                    player_idx,
                    actions,
                };
            }
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Tactics selection phase.
    if state.round_phase == RoundPhase::TacticsSelection {
        enumerate_tactics(state, &mut actions);
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Cooperative end-of-round tactic removal phase (`VoteOne`, host = player 0).
    if state.round_phase == RoundPhase::TacticRemoval {
        for tactic_id in crate::action_pipeline::eligible_removable_tactics(state) {
            actions.push(LegalAction::RemoveTactic { tactic_id });
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    let player = &state.players[player_idx];

    // Pending choice blocks everything else (turn-start tactic pendings reach here;
    // immediate blocking pendings were already handled above).
    if let Some(ref active) = player.pending.active {
        enumerate_pending(active, state, player_idx, undo, &mut actions);
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Combat blocks normal turn.
    if let Some(ref combat) = state.combat {
        if combat.phase == CombatPhase::AssignDamage {
            // AssignDamage phase: enumerate per-attack assignment options
            enumerate_damage_assignments(state, player_idx, &mut actions);
            enumerate_thugs_damage_payment(state, player_idx, &mut actions);
            faction_tokens::enumerate_faction_token_actions(state, player_idx, &mut actions);
            if crate::combat_resolution::unassigned_attacks(
                combat, &state.players[player_idx].id, &state.active_modifiers,
            ).next().is_none() {
                actions.push(LegalAction::EndCombatPhase);
            }
            if undo.can_undo() {
                actions.push(LegalAction::Undo);
            }
        } else {
            enumerate_combat_cards(state, player_idx, combat.phase, &mut actions);
            enumerate_unit_activations(state, player_idx, &mut actions);
            enumerate_skill_activations(state, player_idx, &mut actions);
            enumerate_returnable_skills(state, player_idx, &mut actions);
            enumerate_skill_flip_backs(state, player_idx, &mut actions);
            faction_tokens::enumerate_faction_token_actions(state, player_idx, &mut actions);
            crate::fame::enumerate_remove_magical_seal_actions(state, player_idx, &mut actions);
            // Block/Attack declarations (categories 5-6).
            enumerate_block_declarations(state, player_idx, &mut actions);
            enumerate_block_boost(state, player_idx, &mut actions);
            enumerate_banner_fear(state, player_idx, &mut actions);
            enumerate_cumbersome_actions(state, player_idx, &mut actions);
            enumerate_conversion_actions(state, player_idx, &mut actions);
            enumerate_attack_declarations(state, player_idx, &mut actions);
            enumerate_resolve_attack(state, player_idx, &mut actions);
            enumerate_heroes_assault_payment(state, player_idx, &mut actions);
            // ActivateTactic (The Right Moment can be used during combat).
            if can_activate_tactic_in_combat(state, player_idx) {
                actions.push(LegalAction::ActivateTactic);
            }
            // EndCombatPhase: always available (abandons any pending attack declaration).
            actions.push(LegalAction::EndCombatPhase);
            // Undo (category 12).
            if undo.can_undo() {
                actions.push(LegalAction::Undo);
            }
            if player.has_immediate_spend_mana() {
                immediate_mana::retain_immediate_spend_actions(state, player_idx, &mut actions);
            }
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Cooperative assault Pre-Move window (sequential combat, before moving into city).
    if crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx) {
        cooperative::enumerate_cooperative_pre_move(state, player_idx, undo, &mut actions);
        if player.has_immediate_spend_mana() {
            immediate_mana::retain_immediate_spend_actions(state, player_idx, &mut actions);
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Volkare cooperative assault Pre-Move window (sequential combat, before entering Volkare's hex).
    if crate::volkare_coop::is_in_pre_move(state, player_idx) {
        cooperative::enumerate_volkare_coop_pre_move(state, player_idx, undo, &mut actions);
        if player.has_immediate_spend_mana() {
            immediate_mana::retain_immediate_spend_actions(state, player_idx, &mut actions);
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Must-forfeit / must-announce: hand AND deck both empty, not resting, not in combat.
    // Rulebook rules 3b/3d:
    //   - Solo: forfeit at turn start (announces EoR, Dummy takes final turn, round ends)
    //   - Multiplayer, no announcement yet: must announce end of round at turn start
    //   - Multiplayer, announced by someone else (or turn start already left): must forfeit turn
    if utils::must_forfeit_or_announce(state, player) {
        let pvp_target_ids = sorted_eligible_pvp_target_ids(state, player_idx);
        let has_pvp_targets = !pvp_target_ids.is_empty();

        if crate::end_turn::active_player_count(state) == 1 {
            // Solo or lone survivor: start-of-turn forfeit announces EoR and ends the round
            // (after Dummy's final turn when applicable)
            actions.push(LegalAction::ForfeitTurn);
        } else if turn_options::validate_announce_end_of_round(state, player_idx).is_ok() {
            // Multiplayer at start of turn, no announcement yet: must announce end of round
            actions.push(LegalAction::AnnounceEndOfRound);
        } else if !has_pvp_targets {
            // Multiplayer: end already announced (by self or another player), or turn start
            // already left without meeting minimum turn requirement: must forfeit unless
            // sharing a non-exempt hex with an eligible PvP target.
            actions.push(LegalAction::ForfeitTurn);
        }
        for target_player_id in pvp_target_ids {
            actions.push(LegalAction::InitiatePvp { target_player_id });
        }
        // Ending combat on the last card(s) sets an undo checkpoint, so keep post-combat
        // Puppet Master accessible before forced ForfeitTurn / AnnounceEndOfRound.
        if !player.keepable_enemy_tokens.is_empty() {
            skills::enumerate_skills_matching(state, player_idx, &mut actions, |id| {
                id == mk_data::skills::SKILL_KRANG_PUPPET_MASTER
            });
        }
        if undo.can_undo() {
            actions.push(LegalAction::Undo);
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Hand is all wounds and minimum turn requirement not yet met: the player
    // cannot play any card, so restrict to DeclareRest (slow/normal recovery),
    // mandatory InitiatePvp (when sharing a non-exempt hex with an eligible rival),
    // and card-drawing skills that could provide a playable card.
    if utils::all_wounds_blocks_turn(state, player) {
        skills::enumerate_card_drawing_skills(state, player_idx, &mut actions);
        faction_tokens::enumerate_faction_token_actions(state, player_idx, &mut actions);
        enumerate_pvp_initiations(state, player_idx, &mut actions);
        enumerate_turn_options(state, player_idx, undo, &mut actions);
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Maze/Labyrinth pre-combat Move-spending sub-phase: only Move cards/sideways,
    // chosen unit activation/banners, skills, faction tokens, EnterMazePath,
    // AbandonMazeEntry, and Undo are legal.
    if player.maze_entry.is_some() {
        enumerate_normal_cards(state, player_idx, &mut actions);
        enumerate_unit_activations(state, player_idx, &mut actions);
        enumerate_skill_activations(state, player_idx, &mut actions);
        enumerate_returnable_skills(state, player_idx, &mut actions);
        enumerate_skill_flip_backs(state, player_idx, &mut actions);
        faction_tokens::enumerate_faction_token_actions(state, player_idx, &mut actions);
        turn_options::enumerate_banner_assignments(state, player_idx, &mut actions);
        turn_options::enumerate_banner_courage(state, player_idx, &mut actions);
        sites::enumerate_maze_entry_actions(state, player_idx, &mut actions);
        if undo.can_undo() {
            actions.push(LegalAction::Undo);
        }
        if player.has_immediate_spend_mana() {
            immediate_mana::retain_immediate_spend_actions(state, player_idx, &mut actions);
        }
        return LegalActionSet {
            epoch,
            player_idx,
            actions,
        };
    }

    // Normal turn.
    enumerate_normal_cards(state, player_idx, &mut actions);
    enumerate_unit_activations(state, player_idx, &mut actions);
    enumerate_healing_pool_actions(state, player_idx, &mut actions);
    enumerate_skill_activations(state, player_idx, &mut actions);
    enumerate_returnable_skills(state, player_idx, &mut actions);
    enumerate_skill_flip_backs(state, player_idx, &mut actions);
    faction_tokens::enumerate_faction_token_actions(state, player_idx, &mut actions);
    crate::fame::enumerate_remove_magical_seal_actions(state, player_idx, &mut actions);
    enumerate_moves(state, player_idx, &mut actions);
    enumerate_explores(state, player_idx, &mut actions);
    enumerate_challenges(state, player_idx, &mut actions);
    enumerate_site_actions(state, player_idx, &mut actions);
    crate::commerce::enumerate_learning_advanced_actions(state, player_idx, &mut actions);
    enumerate_incantation_action(state, player_idx, &mut actions);
    enumerate_unit_actions(state, player_idx, &mut actions);
    enumerate_pvp_initiations(state, player_idx, &mut actions);
    cooperative::enumerate_cooperative_actions(state, player_idx, &mut actions);
    enumerate_turn_options(state, player_idx, undo, &mut actions);
    if player.has_immediate_spend_mana() {
        immediate_mana::retain_immediate_spend_actions(state, player_idx, &mut actions);
    }

    LegalActionSet {
        epoch,
        player_idx,
        actions,
    }
}

/// Return sorted player IDs of rivals on `player_idx`'s hex eligible for PvP initiation.
fn sorted_eligible_pvp_target_ids(
    state: &GameState,
    player_idx: usize,
) -> Vec<mk_types::ids::PlayerId> {
    let mut pvp_target_ids: Vec<mk_types::ids::PlayerId> =
        crate::pvp::eligible_pvp_targets(state, player_idx)
            .into_iter()
            .map(|idx| state.players[idx].id.clone())
            .collect();
    pvp_target_ids.sort();
    pvp_target_ids
}

fn enumerate_pvp_initiations(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    for target_player_id in sorted_eligible_pvp_target_ids(state, player_idx) {
        actions.push(LegalAction::InitiatePvp { target_player_id });
    }
}

/// Check if ActivateTactic is available during combat (The Right Moment only).
fn can_activate_tactic_in_combat(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    if player.flags.contains(PlayerFlags::TACTIC_FLIPPED) {
        return false;
    }
    // Only The Right Moment can be activated during combat
    player.selected_tactic.as_ref().map(|t| t.as_str()) == Some(TACTIC_THE_RIGHT_MOMENT)
        && state.end_of_round_announced_by.is_none()
        && !crate::cooperative_assault::is_extra_turn_forbidden(state, player_idx)
}

pub fn is_turn_start_tactic_pending(active: &mk_types::pending::ActivePending) -> bool {
    active.is_turn_start_tactic()
}

fn has_immediate_blocking_pending(player: &PlayerState) -> bool {
    player
        .pending
        .active
        .as_ref()
        .is_some_and(|active| !is_turn_start_tactic_pending(active))
}

fn action_upgrades_pending_player_idx(state: &GameState) -> Option<usize> {
    state.players.iter().position(|p| {
        matches!(
            p.pending.active,
            Some(mk_types::pending::ActivePending::ActionUpgrades(_))
        )
    })
}

/// A setup reward, secret site placement, draft step, Action Upgrades prompt, or pre-draw Pity choice
/// blocks tactics selection, while ordinary tactic decisions still wait until their owner's turn.
pub fn immediate_blocking_pending_player_idx(state: &GameState) -> Option<usize> {
    if state.phase != GamePhase::Round {
        return None;
    }
    match state.round_phase {
        RoundPhase::PlayerTurns => state.players.iter().position(has_immediate_blocking_pending),
        RoundPhase::TacticsSelection => state
            .players
            .iter()
            .position(|p| {
                matches!(
                    p.pending.active,
                    Some(mk_types::pending::ActivePending::InitialAaDraft)
                )
            })
            .or_else(|| {
                if state.round == 1 && state.scenario_config.starting_level > 1 {
                    state.players.iter().position(|p| {
                        matches!(
                            p.pending.active,
                            Some(
                                mk_types::pending::ActivePending::LevelUpReward(_)
                                    | mk_types::pending::ActivePending::HigherLevelDraft(_)
                            )
                        )
                    })
                } else {
                    None
                }
            })
            .or_else(|| action_upgrades_pending_player_idx(state))
            .or_else(|| {
                state.players.iter().position(|p| {
                    matches!(
                        p.pending.active,
                        Some(
                            mk_types::pending::ActivePending::DraftedAaDeckInsert
                                | mk_types::pending::ActivePending::PityWoundChoice
                        )
                    )
                })
            })
            .or_else(|| crate::dungeon_lords::secret_site_pending_player_idx(state)),
        _ => None,
    }
}

/// Return the player ID owning the current turn slot (including Step 8 cooperative
/// end-turn participants and `TacticsSelection` selector), excluding mid-combat
/// cooperative damage-assignment handoffs.
pub(crate) fn turn_owner_player_id(state: &GameState) -> Option<&mk_types::ids::PlayerId> {
    if state.phase == GamePhase::Setup {
        return state
            .hero_auction
            .as_ref()
            .and_then(HeroAuctionState::current_actor_id);
    }
    match state.round_phase {
        RoundPhase::TacticsSelection => immediate_blocking_pending_player_idx(state)
            .map(|idx| &state.players[idx].id)
            .or(state.current_tactic_selector.as_ref()),
        RoundPhase::TacticRemoval => state.players.first().map(|p| &p.id),
        RoundPhase::PlayerTurns => {
            if let Some(idx) = crate::volkare::volkare_attack_active_player(state) {
                return state.players.get(idx).map(|p| &p.id);
            }
            if let Some(idx) = crate::ghostly_attacks::ghostly_attack_active_player(state) {
                return state.players.get(idx).map(|p| &p.id);
            }
            if let Some(idx) = crate::volkare_coop::volkare_coop_active_player_idx(state) {
                return state.players.get(idx).map(|p| &p.id);
            }
            if let Some(coop_id) =
                crate::cooperative_assault::active_cooperative_participant_id(state)
            {
                return Some(coop_id);
            }
            if let Some(step8_idx) =
                crate::cooperative_assault::cooperative_end_turn_participant(state)
            {
                return state.players.get(step8_idx).map(|p| &p.id);
            }
            state.turn_order.get(state.current_player_index as usize)
        }
    }
}

/// Return the currently acting player ID for client/event turn attribution.
pub fn active_player_id(state: &GameState) -> Option<&mk_types::ids::PlayerId> {
    if state.round_phase == RoundPhase::PlayerTurns {
        if let Some(ref pvp) = state.pvp_combat {
            return Some(crate::pvp::pvp_active_player_id(pvp));
        }
    }
    turn_owner_player_id(state)
}

/// Return the Interactive Combat overseer waiting to pick a spare mana die color (`#488`).
fn interactive_combat_overseer_player_id(state: &GameState) -> Option<&mk_types::ids::PlayerId> {
    if state.round_phase != RoundPhase::PlayerTurns {
        return None;
    }
    let ic = state.combat.as_deref()?.interactive_combat.as_ref()?;
    (ic.reveal_status == InteractiveCombatRevealStatus::AwaitingSelection)
        .then_some(&ic.overseer_id)
}

/// Return the player ID that must interact next in single-screen/hotseat routing:
/// prioritizes any out-of-turn immediate blocking pending choice, then unanswered
/// cooperative-assault/Volkare-coop invitees, then the Interactive Combat overseer,
/// then [`active_player_id`].
pub fn interactive_player_id(state: &GameState) -> Option<&mk_types::ids::PlayerId> {
    if let Some(pending_idx) = immediate_blocking_pending_player_idx(state) {
        return state.players.get(pending_idx).map(|player| &player.id);
    }
    if let Some(responder_idx) = crate::cooperative_assault::next_cooperative_responder_idx(state)
    {
        return state.players.get(responder_idx).map(|player| &player.id);
    }
    if let Some(responder_idx) = crate::volkare_coop::next_volkare_coop_responder_idx(state) {
        return state.players.get(responder_idx).map(|player| &player.id);
    }
    if let Some(overseer_id) = interactive_combat_overseer_player_id(state) {
        return Some(overseer_id);
    }
    active_player_id(state)
}

/// Turn, phase, and pending gates matching [`enumerate_legal_actions_with_undo`] for
/// executing [`LegalAction::ReturnInteractiveSkill`].
pub(crate) fn can_execute_return_interactive_skill(state: &GameState, player_idx: usize) -> bool {
    if state.phase != GamePhase::Round
        || state.game_ended
        || state.round_phase != RoundPhase::PlayerTurns
        || player_idx >= state.players.len()
        || immediate_blocking_pending_player_idx(state).is_some()
        || state.pending_cooperative_assault.is_some()
        || state
            .pending_volkare_coop
            .as_ref()
            .is_some_and(|c| {
                matches!(
                    c.phase,
                    VolkareCoopPhase::Proposing | VolkareCoopPhase::AwaitingResponses
                )
            })
        || interactive_combat_overseer_player_id(state).is_some()
        || state.players.iter().any(PlayerState::has_immediate_spend_mana)
        || state
            .combat
            .as_ref()
            .is_some_and(|c| c.phase == CombatPhase::AssignDamage)
    {
        return false;
    }
    if let Some(ref pvp) = state.pvp_combat {
        return match pvp.phase {
            PvpCombatPhase::DefenderAttendance => {
                player_idx == pvp.defender_idx
                    && state.players[player_idx].pending.active.is_none()
            }
            PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee => {
                pvp.sub_phase != PvpSubPhase::AssignDamage
                    && crate::pvp::is_pvp_active_player(state, player_idx)
                    && state.players[player_idx].pending.active.is_none()
            }
        };
    }
    if !is_active_player(state, player_idx) {
        return true;
    }
    let player = &state.players[player_idx];
    player.pending.active.is_none()
        && (state.combat.is_some()
            || crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx)
            || crate::volkare_coop::is_in_pre_move(state, player_idx)
            || (!utils::must_forfeit_or_announce(state, player)
                && !utils::all_wounds_blocks_turn(state, player)))
}

pub(crate) fn is_active_player(state: &GameState, player_idx: usize) -> bool {
    turn_owner_player_id(state)
        .is_some_and(|active_id| *active_id == state.players[player_idx].id)
}
