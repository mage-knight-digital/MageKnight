//! Player vs. Player (PvP) combat initiation, conditions, Defender Attendance,
//! Ranged & Siege phase, Melee phase, Damage Assignment, Artifact Stealing,
//! Forced Retreat, Outcome & Fame, and Special Combat Effects (`#452`–`#459`, `#135`).

use std::collections::BTreeSet;

use mk_data::cards::{CARD_BURNING_SHIELD, CARD_MYSTERIOUS_BOX, CARD_SHIELD_BASH, CARD_WOUND};
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, CombatPhase, CombatType, DeedCardType, Element, EnemyAbilityType,
    PvpArtifactLocation, PvpBlockReason, PvpCombatOutcome, PvpCombatPhase, PvpDefenderAttendance,
    PvpSubPhase, ResistanceElement, SidewaysAs, SiteType, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::ids::{CardId, PlayerId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    BurningShieldMode, EnemyStat as ModEnemyStat, ModifierDuration, ModifierEffect, ModifierScope,
    ModifierSource, RuleOverride,
};
use mk_types::pending::{
    ActivePending, ChoiceResolution, PendingChoice, PendingTacticDecision, PvpBlockEffectTargetKind,
    SelectEnemyTemplate,
};
use mk_types::state::{
    AccumulatedAttack, CombatAccumulator, CooperativeAssaultEndTurn, Crystals, ElementalValues,
    GameState, MysteriousBoxUsage, PlayerFlags, PlayerState, PvpCombatState, PvpPendingAttack,
    PvpUnitContribution, WoundsReceived,
};

use crate::action_result::{ApplyError, ApplyResult};
use crate::combat_resolution;
use crate::end_turn;
use crate::mana;
use crate::modifiers;
use crate::movement;
use crate::undo::UndoStack;

/// Damage required to steal an Artifact during PvP Melee `AssignDamage` (rulebook p. 12).
pub const PVP_ARTIFACT_STEAL_COST: u32 = 5;

const PVP_SELECT_COMBAT_ENEMY_CARD_ID: &str = "select_combat_enemy";
const MOD_PVP_SELECT_ENEMY: &str = "pvp_select_enemy";
const MOD_PVP_SHIELD_BASH_ARMOR: &str = "pvp_shield_bash_armor";

// =============================================================================
// Hex Exemption & Player Presence Queries
// =============================================================================

/// Whether `coord` is a multi-hero PvP-exempt space (open Portal or non-destroyed City).
pub fn is_pvp_exempt_hex(state: &GameState, coord: HexCoord) -> bool {
    state
        .map
        .hexes
        .get(&coord.key())
        .and_then(|h| h.site.as_ref())
        .is_some_and(|site| match site.site_type {
            SiteType::Portal => !state.portal_closed,
            SiteType::City => !state.scenario_config.is_destroyed_city(site.site_type),
            _ => false,
        })
}

/// Indices (sorted ascending) of other active (non-eliminated) players occupying `coord`.
pub fn other_players_on_hex(state: &GameState, player_idx: usize, coord: HexCoord) -> Vec<usize> {
    state
        .players
        .iter()
        .enumerate()
        .filter(|(idx, p)| {
            *idx != player_idx
                && !p.flags.contains(PlayerFlags::ELIMINATED)
                && p.position == Some(coord)
        })
        .map(|(idx, _)| idx)
        .collect()
}

/// Whether `player_idx` currently shares a non-exempt hex with another active player.
pub fn is_sharing_non_exempt_hex(state: &GameState, player_idx: usize) -> bool {
    let Some(coord) = state.players.get(player_idx).and_then(|p| p.position) else {
        return false;
    };
    !is_pvp_exempt_hex(state, coord) && !other_players_on_hex(state, player_idx, coord).is_empty()
}

// =============================================================================
// Initiation & Owned Fortified Site Validation
// =============================================================================

/// Validate whether `aggressor_idx` may initiate PvP against `defender_idx` on `target_hex`.
///
/// When `require_same_hex` is `false`, the aggressor does not need to stand on `target_hex`
/// yet (used for Keep/Tower entry validation and `movement::can_initiate_pvp`).
pub fn validate_pvp_conditions_at_hex(
    state: &GameState,
    aggressor_idx: usize,
    defender_idx: usize,
    target_hex: HexCoord,
    require_same_hex: bool,
) -> Result<(), PvpBlockReason> {
    if state.combat.is_some()
        || state.pvp_combat.is_some()
        || state.pending_cooperative_assault.is_some()
        || state.cooperative_assault.is_some()
        || state.pending_cooperative_assault_end_turn.is_some()
        || state.pending_volkare_attack.is_some()
    {
        return Err(PvpBlockReason::CombatAlreadyActive);
    }
    if !state.scenario_config.pvp_enabled {
        return Err(PvpBlockReason::PvpDisabledByScenario);
    }
    if state.end_of_round_announced_by.is_some() {
        return Err(PvpBlockReason::EndOfRoundAnnounced);
    }
    if state.scenario_end_triggered {
        return Err(PvpBlockReason::EndGameTriggered);
    }
    if aggressor_idx == defender_idx {
        return Err(PvpBlockReason::SelfTarget);
    }

    let aggressor = state
        .players
        .get(aggressor_idx)
        .ok_or(PvpBlockReason::MissingPosition)?;
    let defender = state
        .players
        .get(defender_idx)
        .ok_or(PvpBlockReason::MissingPosition)?;
    if aggressor.flags.contains(PlayerFlags::ELIMINATED) {
        return Err(PvpBlockReason::MissingPosition);
    }
    if defender.flags.contains(PlayerFlags::ELIMINATED) {
        return Err(PvpBlockReason::TargetEliminated);
    }
    if crate::teams::are_allies(state, &aggressor.id, &defender.id) {
        return Err(PvpBlockReason::AlliedTarget);
    }

    if aggressor.flags.intersects(
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::HAS_COMBATTED_THIS_TURN
            | PlayerFlags::IS_RESTING
            | PlayerFlags::HAS_RESTED_THIS_TURN
            | PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED,
    ) || aggressor.pending.has_active()
    {
        return Err(PvpBlockReason::AggressorAlreadyActed);
    }

    if require_same_hex {
        let Some(agg_pos) = aggressor.position else {
            return Err(PvpBlockReason::MissingPosition);
        };
        if agg_pos != target_hex {
            return Err(PvpBlockReason::NotOnSameHex);
        }
    }
    let Some(def_pos) = defender.position else {
        return Err(PvpBlockReason::MissingPosition);
    };
    if def_pos != target_hex {
        return Err(PvpBlockReason::NotOnSameHex);
    }

    if is_pvp_exempt_hex(state, target_hex) {
        let site_type = state
            .map
            .hexes
            .get(&target_hex.key())
            .and_then(|h| h.site.as_ref())
            .map(|s| s.site_type)
            .unwrap_or(SiteType::City);
        return Err(PvpBlockReason::ForbiddenSiteType(site_type));
    }

    if defender
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(PvpBlockReason::DefenderTokenFlipped);
    }

    Ok(())
}

/// Validate whether `aggressor_idx` may initiate PvP against `defender_idx` on their shared hex.
pub fn validate_pvp_initiation(
    state: &GameState,
    aggressor_idx: usize,
    defender_idx: usize,
) -> Result<(), PvpBlockReason> {
    let Some(pos) = state.players.get(aggressor_idx).and_then(|p| p.position) else {
        return Err(PvpBlockReason::MissingPosition);
    };
    validate_pvp_conditions_at_hex(state, aggressor_idx, defender_idx, pos, true)
}

/// Check whether moving onto `target` enters an enemy-owned Keep or ownable Mage Tower
/// while its owner is present.
///
/// - `Ok(Some(owner_idx))` — owner is present and PvP may begin immediately on entry.
/// - `Err(reason)` — owner is present and PvP is disallowed (movement must be blocked).
/// - `Ok(None)` — site is not an owner-occupied enemy fortified site.
pub fn validate_pvp_keep_entry(
    state: &GameState,
    aggressor_idx: usize,
    target: HexCoord,
) -> Result<Option<usize>, PvpBlockReason> {
    let Some(site) = state
        .map
        .hexes
        .get(&target.key())
        .and_then(|h| h.site.as_ref())
    else {
        return Ok(None);
    };
    let Some(owner_id) = movement::enemy_site_owner(state, aggressor_idx, site) else {
        return Ok(None);
    };
    let Some(owner_idx) = state.players.iter().position(|p| {
        !p.flags.contains(PlayerFlags::ELIMINATED)
            && p.id == owner_id
            && p.position == Some(target)
    }) else {
        return Ok(None);
    };
    validate_pvp_conditions_at_hex(state, aggressor_idx, owner_idx, target, false)?;
    Ok(Some(owner_idx))
}

/// Other players on `player_idx`'s current hex who are currently eligible PvP targets.
pub fn eligible_pvp_targets(state: &GameState, player_idx: usize) -> Vec<usize> {
    let Some(coord) = state.players.get(player_idx).and_then(|p| p.position) else {
        return Vec::new();
    };
    other_players_on_hex(state, player_idx, coord)
        .into_iter()
        .filter(|&target_idx| validate_pvp_initiation(state, player_idx, target_idx).is_ok())
        .collect()
}

/// Player ID that should act next within an active PvP combat.
pub fn pvp_active_player_id(pvp: &PvpCombatState) -> &PlayerId {
    match pvp.phase {
        PvpCombatPhase::DefenderAttendance => &pvp.defender_id,
        PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee => match pvp.sub_phase {
            PvpSubPhase::Block => {
                if pvp.current_attacker_id.as_ref() == Some(&pvp.aggressor_id) {
                    &pvp.defender_id
                } else {
                    &pvp.aggressor_id
                }
            }
            PvpSubPhase::Attack | PvpSubPhase::AssignDamage => {
                pvp.current_attacker_id.as_ref().unwrap_or(&pvp.aggressor_id)
            }
        },
    }
}

// =============================================================================
// Combat Entry & Initiation
// =============================================================================

/// Enter PvP combat between `aggressor_idx` and `defender_idx` on `combat_hex_coord`.
///
/// Ends the aggressor's movement, marks the aggressor as having taken an action and
/// combatted this turn, installs `GameState::pvp_combat` in `DefenderAttendance`, and
/// prepares pre-attendance before-turn/other-player effects.
pub fn enter_pvp_combat(
    state: &mut GameState,
    aggressor_idx: usize,
    defender_idx: usize,
    combat_hex_coord: HexCoord,
    aggressor_origin: Option<HexCoord>,
    is_at_fortified_site: bool,
) {
    let aggressor_id = state.players[aggressor_idx].id.clone();
    let defender_id = state.players[defender_idx].id.clone();

    let aggressor = &mut state.players[aggressor_idx];
    aggressor.move_points = 0;
    aggressor.healing_points = 0;
    aggressor.flags.remove(PlayerFlags::IS_INTERACTING);
    aggressor
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);

    state.pvp_combat = Some(Box::new(PvpCombatState {
        aggressor_id,
        aggressor_idx,
        defender_id,
        defender_idx,
        combat_hex_coord,
        aggressor_origin,
        is_at_fortified_site,
        phase: PvpCombatPhase::DefenderAttendance,
        sub_phase: PvpSubPhase::Attack,
        current_attacker_id: None,
        defender_attendance: None,
        consecutive_passes: 0,
        pre_attendance_plunder_checked: false,
        pending_attack: None,
        swiftness_removed: false,
        current_attack_unit_ids: Vec::new(),
        current_attack_unit_pools: Default::default(),
        current_block_unit_ids: Vec::new(),
        current_attack_mana_spent: 0,
        last_block_reduced_to_zero_by: None,
        blocked_units_by_player: Default::default(),
        blocked_enemy_counts_by_player: Default::default(),
        possessed_attacks: Default::default(),
        deferred_melee_attacks: Default::default(),
        wounds_to_hand_by_player: Default::default(),
        non_enemy_wounds_to_hand_pre_attack: Default::default(),
    }));

    prepare_defender_pre_attendance(state);
}

/// Apply `LegalAction::InitiatePvp`.
pub fn apply_initiate_pvp(
    state: &mut GameState,
    player_idx: usize,
    target_player_id: &PlayerId,
) -> Result<ApplyResult, ApplyError> {
    let defender_idx = state
        .players
        .iter()
        .position(|p| &p.id == target_player_id)
        .ok_or_else(|| {
            ApplyError::InternalError(format!("PvP target player not found: {target_player_id}"))
        })?;
    validate_pvp_initiation(state, player_idx, defender_idx)
        .map_err(|reason| ApplyError::InternalError(reason.to_string()))?;

    let combat_hex_coord = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError(PvpBlockReason::MissingPosition.to_string()))?;
    let aggressor_id = state.players[player_idx].id.clone();
    let is_at_fortified_site = state
        .map
        .hexes
        .get(&combat_hex_coord.key())
        .and_then(|h| h.site.as_ref())
        .is_some_and(|site| match site.site_type {
            SiteType::MageTower => true,
            SiteType::Keep => site.owner.as_ref() != Some(&aggressor_id),
            _ => false,
        });
    let aggressor_origin = state.players[player_idx].last_move_from;

    enter_pvp_combat(
        state,
        player_idx,
        defender_idx,
        combat_hex_coord,
        aggressor_origin,
        is_at_fortified_site,
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

// =============================================================================
// Defender Attendance State Machine (#453)
// =============================================================================

fn maybe_offer_defender_plunder(state: &mut GameState) {
    let (defender_idx, should_check) = {
        let Some(ref pvp) = state.pvp_combat else {
            return;
        };
        if pvp.phase != PvpCombatPhase::DefenderAttendance
            || pvp.defender_attendance.is_some()
            || pvp.pre_attendance_plunder_checked
        {
            return;
        }
        (pvp.defender_idx, !state.players[pvp.defender_idx].pending.has_active())
    };
    if !should_check {
        return;
    }
    if let Some(ref mut pvp) = state.pvp_combat {
        pvp.pre_attendance_plunder_checked = true;
    }
    end_turn::apply_plunder_decision(state, defender_idx);
}

/// Offer the deferred Village plunder prompt once no pending blocks it, even after
/// Full attendance has been chosen. Returns `true` if a new pending was opened and
/// callers must pause before starting `RangedSiege`.
fn maybe_offer_deferred_plunder_before_ranged_siege(
    state: &mut GameState,
    defender_idx: usize,
) -> bool {
    let plunder_pending = state
        .pvp_combat
        .as_ref()
        .is_some_and(|p| !p.pre_attendance_plunder_checked);
    if !plunder_pending {
        return false;
    }
    if let Some(ref mut pvp) = state.pvp_combat {
        pvp.pre_attendance_plunder_checked = true;
    }
    end_turn::apply_plunder_decision(state, defender_idx);
    state.players[defender_idx].pending.has_active()
}

/// Prepare defender pre-attendance before-turn / other-player actions when entering PvP.
pub fn prepare_defender_pre_attendance(state: &mut GameState) {
    let Some(defender_idx) = state.pvp_combat.as_ref().map(|p| p.defender_idx) else {
        return;
    };

    // 1. Refresh or clear deferred Rethink / ManaSteal / Preparation pendings against live state.
    end_turn::refresh_or_clear_turn_start_tactic_pending(state, defender_idx);

    // 2. Offer Village plunder before SparingPower (matching `advance_from_turn_slot`) so choosing
    //    Partial immediately after resolving Plunder cannot skip the Village plunder prompt.
    maybe_offer_defender_plunder(state);

    // 3. Offer Sparing Power before-turn prompt if unflipped, unused this turn, and unblocked.
    end_turn::maybe_offer_sparing_power(state, defender_idx);
}

/// Advance `DefenderAttendance` transitions after any dispatched action.
pub(crate) fn sync_defender_attendance_transitions(state: &mut GameState) {
    let (defender_idx, attendance) = {
        let Some(ref pvp) = state.pvp_combat else {
            return;
        };
        if pvp.phase != PvpCombatPhase::DefenderAttendance {
            return;
        }
        (pvp.defender_idx, pvp.defender_attendance)
    };

    if state.players[defender_idx].pending.has_active() {
        return;
    }

    match attendance {
        None => {
            maybe_offer_defender_plunder(state);
            end_turn::maybe_offer_sparing_power(state, defender_idx);
        }
        Some(PvpDefenderAttendance::Full) => {
            if maybe_offer_deferred_plunder_before_ranged_siege(state, defender_idx) {
                return;
            }
            begin_pvp_ranged_siege(state);
        }
        Some(PvpDefenderAttendance::Partial) => {}
    }
}

/// Whether the defender has at least one non-Wound card in hand (required for Full Attendance).
pub fn defender_can_fully_attend(player: &PlayerState) -> bool {
    player.hand.iter().any(|c| c.as_str() != CARD_WOUND)
}

/// Apply `LegalAction::ChoosePvpAttendance`.
pub fn apply_choose_pvp_attendance(
    state: &mut GameState,
    player_idx: usize,
    attendance: PvpDefenderAttendance,
) -> Result<ApplyResult, ApplyError> {
    let (defender_idx, defender_id) = {
        let pvp = state
            .pvp_combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("No active PvP combat".into()))?;
        if pvp.phase != PvpCombatPhase::DefenderAttendance {
            return Err(ApplyError::InternalError(
                "PvP combat is not in DefenderAttendance phase".into(),
            ));
        }
        if pvp.defender_attendance.is_some() {
            return Err(ApplyError::InternalError(
                "Defender attendance has already been chosen".into(),
            ));
        }
        if player_idx != pvp.defender_idx {
            return Err(ApplyError::InternalError(
                "Only the PvP defender may choose attendance".into(),
            ));
        }
        (pvp.defender_idx, pvp.defender_id.clone())
    };

    if let Some(ref active) = state.players[defender_idx].pending.active {
        if !active.is_turn_start_tactic() {
            return Err(ApplyError::InternalError(
                "Must resolve blocking pending choice before choosing PvP attendance".into(),
            ));
        }
    }

    match attendance {
        PvpDefenderAttendance::Full => {
            if !defender_can_fully_attend(&state.players[defender_idx]) {
                return Err(ApplyError::InternalError(
                    "Full attendance requires at least one non-Wound card in hand".into(),
                ));
            }
            if let Some(ref mut pvp) = state.pvp_combat {
                pvp.defender_attendance = Some(PvpDefenderAttendance::Full);
            }
            state.players[defender_idx]
                .flags
                .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE);

            // Start the defender's next turn in advance (expires UntilNextTurn modifiers and
            // interactive skills, grants ManaClaimSustained tokens and turn-start site mana).
            end_turn::start_player_turn(state, defender_idx);
            end_turn::refresh_or_clear_turn_start_tactic_pending(state, defender_idx);

            if !state.players[defender_idx].pending.has_active()
                && !maybe_offer_deferred_plunder_before_ranged_siege(state, defender_idx)
            {
                begin_pvp_ranged_siege(state);
            }
        }
        PvpDefenderAttendance::Partial => {
            if let Some(ref mut pvp) = state.pvp_combat {
                pvp.defender_attendance = Some(PvpDefenderAttendance::Partial);
            }
            let is_sparing_power = matches!(
                state.players[defender_idx].pending.active,
                Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
            );
            if is_sparing_power {
                // Leave SPARING_POWER_USED_THIS_TURN unset so the defender's regular turn
                // re-offers Sparing Power (after any Village PlunderDecision).
                let defender = &mut state.players[defender_idx];
                defender.pending.active = None;
                defender.flags.remove(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
            } else {
                // Stash Rethink / ManaSteal / Preparation until PvP ends.
                state.players[defender_idx]
                    .pending
                    .stash_turn_start_pending();
            }
            begin_pvp_ranged_siege(state);
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::PvpAttendanceChosen {
            player_id: defender_id,
            attendance,
        }],
    })
}

fn begin_pvp_ranged_siege(state: &mut GameState) {
    let Some(ref mut pvp) = state.pvp_combat else {
        return;
    };
    pvp.phase = PvpCombatPhase::RangedSiege;
    pvp.sub_phase = PvpSubPhase::Attack;
    pvp.current_attacker_id = Some(pvp.defender_id.clone());
    pvp.consecutive_passes = 0;
    pvp.pending_attack = None;
    pvp.swiftness_removed = false;
    pvp.current_attack_unit_ids.clear();
    pvp.current_attack_unit_pools.clear();
    pvp.current_block_unit_ids.clear();
    pvp.current_attack_mana_spent = 0;
    pvp.last_block_reduced_to_zero_by = None;
}

// =============================================================================
// Active Combat Queries, Attack/Block Math & Phase Alternation (#454, #455)
// =============================================================================

/// Result of evaluating a blocker's accumulated block against a committed PvP attack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PvpBlockEvaluation {
    /// Multi-element effective block (efficient + floor(inefficient / 2), normal + swift).
    pub effective_block: u32,
    /// Actual attack damage removed (in Ranged/Siege without `swiftness_removed`, normal block is 2:1).
    pub damage_reduction: u32,
    /// Damage remaining after blocking (`attack_total.saturating_sub(damage_reduction)`).
    pub remaining_damage: u32,
}

/// Active `CombatPhase` for either PvE (`state.combat`) or PvP (`RangedSiege`/`Melee`).
///
/// Returns `None` outside combat and during `PvpCombatPhase::DefenderAttendance`.
pub fn combat_phase_for_state(state: &GameState) -> Option<CombatPhase> {
    state
        .combat
        .as_ref()
        .map(|c| c.phase)
        .or_else(|| state.pvp_combat.as_deref().and_then(pvp_phase_as_combat_phase))
}

/// Whether the game is currently inside an active PvE or PvP combat exchange.
///
/// Returns `false` during `PvpCombatPhase::DefenderAttendance`.
pub fn is_in_any_combat(state: &GameState) -> bool {
    combat_phase_for_state(state).is_some()
}

/// Whether `player_idx` is the participant allowed to act in the current PvP state.
pub fn is_pvp_active_player(state: &GameState, player_idx: usize) -> bool {
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    state
        .pvp_combat
        .as_deref()
        .is_some_and(|pvp| pvp_active_player_id(pvp) == &player.id)
}

/// Derive `(attacker_idx, blocker_idx)` from `pvp.current_attacker_id`.
pub fn pvp_attacker_and_blocker_idx(pvp: &PvpCombatState) -> (usize, usize) {
    if pvp.current_attacker_id.as_ref() == Some(&pvp.defender_id) {
        (pvp.defender_idx, pvp.aggressor_idx)
    } else {
        (pvp.aggressor_idx, pvp.defender_idx)
    }
}

/// Return the opposing participant's player index if `player_idx` is in this PvP combat.
pub fn pvp_opponent_idx(pvp: &PvpCombatState, player_idx: usize) -> Option<usize> {
    if player_idx == pvp.aggressor_idx {
        Some(pvp.defender_idx)
    } else if player_idx == pvp.defender_idx {
        Some(pvp.aggressor_idx)
    } else {
        None
    }
}

/// Whether `player_idx`'s opponent currently has at least one unwounded unit.
pub fn pvp_has_any_unwounded_opponent_unit(
    state: &GameState,
    pvp: &PvpCombatState,
    player_idx: usize,
) -> bool {
    pvp_opponent_idx(pvp, player_idx)
        .and_then(|opp_idx| state.players.get(opp_idx))
        .is_some_and(|opp| opp.units.iter().any(|u| !u.wounded))
}

/// Accumulate mana spent by the current PvP attacker during `PvpSubPhase::Attack` (#135).
pub(crate) fn record_pvp_attack_mana_spent(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
) {
    if amount == 0 {
        return;
    }
    let Some(player_id) = state.players.get(player_idx).map(|p| p.id.clone()) else {
        return;
    };
    let Some(pvp) = state.pvp_combat.as_deref_mut() else {
        return;
    };
    if pvp.phase != PvpCombatPhase::DefenderAttendance
        && pvp.sub_phase == PvpSubPhase::Attack
        && pvp.current_attacker_id.as_ref() == Some(&player_id)
    {
        pvp.current_attack_mana_spent = pvp.current_attack_mana_spent.saturating_add(amount);
    }
}

/// Whether `player_idx` is attacking against a fortified defender without `IgnoreFortification`
/// or a player-created `AbilityNullifier(Fortified)` modifier.
pub fn is_pvp_fortified_for_player(
    state: &GameState,
    pvp: &PvpCombatState,
    player_idx: usize,
) -> bool {
    if !pvp.is_at_fortified_site || player_idx != pvp.aggressor_idx {
        return false;
    }
    if modifiers::is_rule_active(state, player_idx, RuleOverride::IgnoreFortification) {
        return false;
    }
    let player_id = &state.players[player_idx].id;
    !state.active_modifiers.iter().any(|m| {
        m.created_by_player_id == *player_id
            && matches!(
                m.effect,
                ModifierEffect::AbilityNullifier {
                    ability: Some(EnemyAbilityType::Fortified),
                    ..
                }
            )
    })
}

/// Whether PvP fortification currently blocks non-Siege Ranged attacks for `player_idx`.
pub fn is_pvp_ranged_blocked(state: &GameState, player_idx: usize) -> bool {
    state.pvp_combat.as_deref().is_some_and(|pvp| {
        pvp.phase == PvpCombatPhase::RangedSiege
            && pvp.sub_phase == PvpSubPhase::Attack
            && is_pvp_fortified_for_player(state, pvp, player_idx)
            && !crate::combat::has_ranged_to_siege_modifier(state, player_idx)
    })
}

/// Whether sideways cards are blocked in the current PvP sub-phase (`RangedSiege` + `Attack`).
pub fn is_pvp_sideways_blocked(state: &GameState) -> bool {
    state.pvp_combat.as_deref().is_some_and(|pvp| {
        pvp.phase == PvpCombatPhase::RangedSiege && pvp.sub_phase == PvpSubPhase::Attack
    })
}

/// Whether `PlayCardSideways { sideways_as }` is allowed under PvP rules.
///
/// Always returns `true` outside PvP combat.
pub fn is_pvp_sideways_allowed(state: &GameState, sideways_as: SidewaysAs) -> bool {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return true;
    };
    matches!(
        (pvp.phase, pvp.sub_phase, sideways_as),
        (PvpCombatPhase::Melee, PvpSubPhase::Attack, SidewaysAs::Attack)
            | (
                PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee,
                PvpSubPhase::Block,
                SidewaysAs::Block
            )
    )
}

/// Hook for #459: mark the current PvP Ranged/Siege exchange as having Swiftness removed (1:1 block).
pub fn set_pvp_swiftness_removed(state: &mut GameState) {
    if let Some(ref mut pvp) = state.pvp_combat {
        pvp.swiftness_removed = true;
    }
}

/// Record exact elemental attack deltas contributed by `unit_instance_id` during PvP `Attack`.
pub(crate) fn record_pvp_unit_attack_delta(
    state: &mut GameState,
    unit_instance_id: &UnitInstanceId,
    delta: AccumulatedAttack,
) {
    let Some(ref mut pvp) = state.pvp_combat else {
        return;
    };
    if pvp.sub_phase != PvpSubPhase::Attack {
        return;
    }
    if !pvp.current_attack_unit_ids.contains(unit_instance_id) {
        pvp.current_attack_unit_ids.push(unit_instance_id.clone());
    }
    let entry = pvp
        .current_attack_unit_pools
        .entry(unit_instance_id.clone())
        .or_default();
    entry.normal = entry.normal.saturating_add(delta.normal);
    entry.normal_elements = combat_resolution::add_elements(&entry.normal_elements, &delta.normal_elements);
    entry.ranged = entry.ranged.saturating_add(delta.ranged);
    entry.ranged_elements = combat_resolution::add_elements(&entry.ranged_elements, &delta.ranged_elements);
    entry.siege = entry.siege.saturating_add(delta.siege);
    entry.siege_elements = combat_resolution::add_elements(&entry.siege_elements, &delta.siege_elements);
}

/// Record a unit that contributed to the current PvP `Block` (for `ScalingFactor::PerEnemy`).
pub(crate) fn record_pvp_blocking_unit(
    state: &mut GameState,
    unit_instance_id: &UnitInstanceId,
) {
    let Some(ref mut pvp) = state.pvp_combat else {
        return;
    };
    if pvp.sub_phase == PvpSubPhase::Block
        && !pvp.current_block_unit_ids.contains(unit_instance_id)
    {
        pvp.current_block_unit_ids.push(unit_instance_id.clone());
    }
}

/// Eligible elemental attack values from a specific `AccumulatedAttack` pool for the current PvP phase.
fn eligible_attack_elements_from_pool(
    state: &GameState,
    pvp: &PvpCombatState,
    player_idx: usize,
    acc: &AccumulatedAttack,
) -> ElementalValues {
    let mut elements = match pvp.phase {
        PvpCombatPhase::DefenderAttendance => return ElementalValues::default(),
        PvpCombatPhase::RangedSiege => {
            if is_pvp_fortified_for_player(state, pvp, player_idx) {
                acc.siege_elements
            } else {
                combat_resolution::add_elements(&acc.ranged_elements, &acc.siege_elements)
            }
        }
        PvpCombatPhase::Melee => combat_resolution::add_elements(
            &acc.normal_elements,
            &combat_resolution::add_elements(&acc.ranged_elements, &acc.siege_elements),
        ),
    };

    let player_id = &state.players[player_idx].id;
    if pvp.phase == PvpCombatPhase::Melee
        && modifiers::modifiers_for(
            &state.active_modifiers,
            modifiers::ModifierTarget::Player(player_id),
        )
        .any(|m| matches!(m.effect, ModifierEffect::DoublePhysicalAttacks))
    {
        elements.physical = elements.physical.saturating_mul(2);
    }

    elements
}

/// Eligible accumulated attack elements for `player_idx` in the current PvP phase.
pub fn pvp_eligible_attack_elements(
    state: &GameState,
    pvp: &PvpCombatState,
    player_idx: usize,
) -> ElementalValues {
    eligible_attack_elements_from_pool(
        state,
        pvp,
        player_idx,
        &state.players[player_idx].combat_accumulator.attack,
    )
}

/// Evaluate accumulated normal and swift block elements against a committed PvP attack.
///
/// When `is_swift_like` is true (`RangedSiege` without `swiftness_removed`), normal block
/// reduces damage 2:1 (`effective_normal / 2`) while `swift_block_elements` reduces 1:1.
pub fn evaluate_pvp_block(
    attack_elements: &ElementalValues,
    block_elements: &ElementalValues,
    swift_block_elements: &ElementalValues,
    is_swift_like: bool,
) -> PvpBlockEvaluation {
    let effective_normal =
        combat_resolution::calculate_effective_pvp_block(block_elements, attack_elements);
    let effective_swift =
        combat_resolution::calculate_effective_pvp_block(swift_block_elements, attack_elements);
    let damage_reduction = if is_swift_like {
        effective_normal / 2 + effective_swift
    } else {
        effective_normal + effective_swift
    };
    let effective_block = effective_normal + effective_swift;
    let remaining_damage = attack_elements.total().saturating_sub(damage_reduction);
    PvpBlockEvaluation {
        effective_block,
        damage_reduction,
        remaining_damage,
    }
}

fn clear_pvp_participant_accumulators(state: &mut GameState, aggressor_idx: usize, defender_idx: usize) {
    if let Some(agg) = state.players.get_mut(aggressor_idx) {
        agg.combat_accumulator = CombatAccumulator::default();
        crate::combat::clear_attack_defeat_trackers(agg);
    }
    if let Some(def) = state.players.get_mut(defender_idx) {
        def.combat_accumulator = CombatAccumulator::default();
        crate::combat::clear_attack_defeat_trackers(def);
    }
}

/// Drain deferred Melee attacks (`PossessEnemy`, `BurningShield` Attack from `RangedSiege`)
/// and apply pending `Dueling` attack bonus when `attacker_idx` enters `(Melee, Attack)`.
pub(crate) fn grant_pending_melee_attack_bonuses(state: &mut GameState, attacker_idx: usize) {
    let Some(attacker_id) = state.players.get(attacker_idx).map(|p| p.id.clone()) else {
        return;
    };
    let (possessed, deferred) = {
        let Some(pvp) = state.pvp_combat.as_deref_mut() else {
            return;
        };
        if pvp.phase != PvpCombatPhase::Melee || pvp.sub_phase != PvpSubPhase::Attack {
            return;
        }
        (
            pvp.possessed_attacks.remove(&attacker_id),
            pvp.deferred_melee_attacks.remove(&attacker_id),
        )
    };
    for pool in [possessed, deferred].into_iter().flatten() {
        for (elem, amt) in [
            (Element::Physical, pool.physical),
            (Element::Fire, pool.fire),
            (Element::Ice, pool.ice),
            (Element::ColdFire, pool.cold_fire),
        ] {
            if amt > 0 {
                crate::combat::apply_attack_with_modifiers(
                    state,
                    attacker_idx,
                    amt,
                    CombatType::Melee,
                    elem,
                );
            }
        }
    }
    crate::skills::skills_complex::apply_dueling_attack_bonus(state, attacker_idx);
    crate::effect_queue::apply_dodge_and_weave_attack_bonus(state, attacker_idx);
}

/// Transition PvP combat from `RangedSiege` to `Melee` (Aggressor attacks first).
pub fn begin_pvp_melee(state: &mut GameState) -> Vec<GameEvent> {
    let Some(ref mut pvp) = state.pvp_combat else {
        return Vec::new();
    };
    let aggressor_idx = pvp.aggressor_idx;
    let defender_idx = pvp.defender_idx;
    let aggressor_id = pvp.aggressor_id.clone();

    pvp.phase = PvpCombatPhase::Melee;
    pvp.sub_phase = PvpSubPhase::Attack;
    pvp.current_attacker_id = Some(aggressor_id.clone());
    pvp.consecutive_passes = 0;
    pvp.pending_attack = None;
    pvp.swiftness_removed = false;
    pvp.current_attack_unit_ids.clear();
    pvp.current_attack_unit_pools.clear();
    pvp.current_block_unit_ids.clear();
    pvp.current_attack_mana_spent = 0;
    pvp.last_block_reduced_to_zero_by = None;

    clear_pvp_participant_accumulators(state, aggressor_idx, defender_idx);
    grant_pending_melee_attack_bonuses(state, aggressor_idx);

    vec![GameEvent::PvpPhaseChanged {
        phase: PvpCombatPhase::Melee,
        sub_phase: PvpSubPhase::Attack,
        active_player_id: aggressor_id,
    }]
}

/// Contract consumed by #456: after damage assignment completes, clear the pending
/// exchange, reset accumulators, and swap attacker role in `PvpSubPhase::Attack`.
pub fn advance_after_pvp_damage_assignment(state: &mut GameState) -> Vec<GameEvent> {
    let Some(ref mut pvp) = state.pvp_combat else {
        return Vec::new();
    };
    let aggressor_idx = pvp.aggressor_idx;
    let defender_idx = pvp.defender_idx;
    let (_, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
    let next_attacker_id = if blocker_idx == pvp.aggressor_idx {
        pvp.aggressor_id.clone()
    } else {
        pvp.defender_id.clone()
    };
    let phase = pvp.phase;

    pvp.pending_attack = None;
    pvp.swiftness_removed = false;
    pvp.current_attack_unit_ids.clear();
    pvp.current_attack_unit_pools.clear();
    pvp.current_block_unit_ids.clear();
    pvp.current_attack_mana_spent = 0;
    pvp.last_block_reduced_to_zero_by = None;
    pvp.sub_phase = PvpSubPhase::Attack;
    pvp.consecutive_passes = 0;
    pvp.current_attacker_id = Some(next_attacker_id.clone());

    clear_pvp_participant_accumulators(state, aggressor_idx, defender_idx);
    if phase == PvpCombatPhase::Melee {
        grant_pending_melee_attack_bonuses(state, blocker_idx);
    }

    vec![GameEvent::PvpPhaseChanged {
        phase,
        sub_phase: PvpSubPhase::Attack,
        active_player_id: next_attacker_id,
    }]
}

/// Cancel the active PvP attack (skipping Block and Damage phases, rulebook p. 12).
///
/// Attacker cards remain in `play_area`, attacker Units remain `Spent`, `0` damage
/// is dealt, and PvP combat continues with the blocker entering `PvpSubPhase::Attack`.
pub fn cancel_current_pvp_attack(state: &mut GameState) -> Vec<GameEvent> {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return Vec::new();
    };
    if pvp.phase == PvpCombatPhase::DefenderAttendance
        || !matches!(pvp.sub_phase, PvpSubPhase::Block | PvpSubPhase::AssignDamage)
        || pvp.pending_attack.is_none()
    {
        return Vec::new();
    }
    let phase = pvp.phase;
    let aggressor_idx = pvp.aggressor_idx;
    let defender_idx = pvp.defender_idx;
    let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
    let attacker_id = state.players[attacker_idx].id.clone();
    let blocker_id = state.players[blocker_idx].id.clone();

    let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
    pvp.pending_attack = None;
    pvp.swiftness_removed = false;
    pvp.consecutive_passes = 0;
    pvp.current_attack_unit_ids.clear();
    pvp.current_attack_unit_pools.clear();
    pvp.current_block_unit_ids.clear();
    pvp.current_attack_mana_spent = 0;
    pvp.last_block_reduced_to_zero_by = None;
    pvp.sub_phase = PvpSubPhase::Attack;
    pvp.current_attacker_id = Some(blocker_id.clone());

    remove_untriggered_burning_shields(state, &blocker_id);
    clear_pvp_participant_accumulators(state, aggressor_idx, defender_idx);
    if phase == PvpCombatPhase::Melee {
        grant_pending_melee_attack_bonuses(state, blocker_idx);
    }

    vec![
        GameEvent::PvpAttackCancelled {
            attacker_id,
            blocker_id: blocker_id.clone(),
            phase,
        },
        GameEvent::PvpPhaseChanged {
            phase,
            sub_phase: PvpSubPhase::Attack,
            active_player_id: blocker_id,
        },
    ]
}

/// End PvP combat as a draw after two consecutive passes in `Melee`.
///
/// Withdraws the aggressor to `aggressor_origin` without triggering rampaging provocation,
/// tile reveal, site assault, or immediate Forced Withdrawal wounds (rulebook p. 12),
/// then runs `finish_pvp_combat` and emits `PlayerMoved` (strictly before `PvpCombatEnded`).
pub fn finish_pvp_combat_draw(state: &mut GameState) -> Vec<GameEvent> {
    let (aggressor_idx, aggressor_id, defender_id, combat_hex_coord, aggressor_origin) = {
        let Some(pvp) = state.pvp_combat.as_deref() else {
            return Vec::new();
        };
        (
            pvp.aggressor_idx,
            pvp.aggressor_id.clone(),
            pvp.defender_id.clone(),
            pvp.combat_hex_coord,
            pvp.aggressor_origin,
        )
    };

    let mut events = Vec::new();
    if let Some(origin) = aggressor_origin {
        if let Some(aggressor) = state.players.get_mut(aggressor_idx) {
            aggressor.position = Some(origin);
            // Remove the failed PvP destination so EndTurn Forced Withdrawal backtracks
            // from `origin`, never back onto `combat_hex_coord` (matching combat_end.rs).
            if aggressor.turn_move_history.len() >= 2
                && aggressor.turn_move_history[aggressor.turn_move_history.len() - 2] == origin
            {
                aggressor.turn_move_history.pop();
            }
        }
        events.push(GameEvent::PlayerMoved {
            player_id: aggressor_id.clone(),
            from: combat_hex_coord,
            to: origin,
        });
    }

    finish_pvp_combat(state);

    events.push(GameEvent::PvpCombatEnded {
        aggressor_id,
        defender_id,
        outcome: PvpCombatOutcome::Draw,
        victor_id: None,
        loser_id: None,
        fame_gained: 0,
        aggressor_withdrew_to: aggressor_origin,
        keep_transferred: false,
    });
    events
}

// =============================================================================
// Damage Assignment, Artifact Stealing, Forced Retreat & Outcome (#456–#458)
// =============================================================================

/// Whether `card_id` is an Artifact card eligible to be stolen in PvP Melee.
pub fn is_stealable_artifact_card(card_id: &CardId) -> bool {
    mk_data::cards::get_card(card_id.as_str())
        .is_some_and(|def| def.card_type == DeedCardType::Artifact)
}

fn mysterious_box_in_play_area_is_stealable(blocker: &PlayerState) -> bool {
    blocker
        .mysterious_box_state
        .as_ref()
        .is_none_or(|b| b.used_as == MysteriousBoxUsage::Basic)
}

fn return_mysterious_box_revealed_artifact(state: &mut GameState, blocker_idx: usize) {
    if let Some(mbs) = state.players[blocker_idx].mysterious_box_state.take() {
        state.decks.artifact_deck.push(mbs.revealed_artifact_id);
    }
}

/// Enumerate all Artifacts stealable from `blocker_idx` in canonical deterministic order.
pub fn stealable_pvp_artifacts(
    state: &GameState,
    blocker_idx: usize,
) -> Vec<(CardId, PvpArtifactLocation, Option<UnitInstanceId>)> {
    let Some(blocker) = state.players.get(blocker_idx) else {
        return Vec::new();
    };
    let mut result = Vec::new();

    // 1. Discard pile (unique, sorted lexicographically)
    let discard_ids: BTreeSet<&CardId> = blocker
        .discard
        .iter()
        .filter(|id| is_stealable_artifact_card(id))
        .collect();
    for id in discard_ids {
        result.push((id.clone(), PvpArtifactLocation::Discard, None));
    }

    // 2. Play area (unique, sorted lexicographically; Mysterious Box only if Basic)
    let play_area_ids: BTreeSet<&CardId> = blocker
        .play_area
        .iter()
        .filter(|id| {
            is_stealable_artifact_card(id)
                && (id.as_str() != CARD_MYSTERIOUS_BOX
                    || mysterious_box_in_play_area_is_stealable(blocker))
        })
        .collect();
    for id in play_area_ids {
        result.push((id.clone(), PvpArtifactLocation::PlayArea, None));
    }

    // 3. Wounded units' attached banners (deduplicated, sorted by (unit_instance_id, banner_id))
    let wounded_banners: BTreeSet<(&UnitInstanceId, &CardId)> = blocker
        .attached_banners
        .iter()
        .filter(|b| {
            is_stealable_artifact_card(&b.banner_id)
                && blocker
                    .units
                    .iter()
                    .any(|u| u.instance_id == b.unit_instance_id && u.wounded)
        })
        .map(|b| (&b.unit_instance_id, &b.banner_id))
        .collect();
    for (unit_id, banner_id) in wounded_banners {
        result.push((
            banner_id.clone(),
            PvpArtifactLocation::WoundedUnit,
            Some(unit_id.clone()),
        ));
    }

    result
}

/// Validate a Forced Retreat destination and return its unmodified Move cost (including wall edge).
pub fn validate_retreat_destination(
    state: &GameState,
    blocker_idx: usize,
    combat_hex: HexCoord,
    destination: HexCoord,
) -> Option<u32> {
    if destination.distance(combat_hex) != 1 {
        return None;
    }
    let hex = state.map.hexes.get(&destination.key())?;
    // Rulebook p. 12: unmodified site/terrain passability & cost (ignores movement modifiers/TerrainSafe).
    let base_cost = movement::unmodified_site_or_terrain_cost(state, destination, hex)?;
    if hex
        .site
        .as_ref()
        .is_some_and(|s| s.site_type == SiteType::City && !state.scenario_config.cities_can_be_entered)
    {
        return None;
    }
    if !movement::is_safe_space(state, blocker_idx, destination) {
        return None;
    }
    let wall_cost = u32::from(movement::has_wall_between(
        &state.map,
        combat_hex,
        destination,
    ));
    Some(base_cost + wall_cost)
}

/// List all valid Forced Retreat destinations adjacent to `combat_hex` affordable with `available_damage`.
pub fn valid_retreat_destinations(
    state: &GameState,
    blocker_idx: usize,
    combat_hex: HexCoord,
    available_damage: u32,
) -> Vec<(HexCoord, u32)> {
    let mut destinations = Vec::new();
    for &dir in &HexDirection::ALL {
        let dest = combat_hex.neighbor(dir);
        if let Some(cost) = validate_retreat_destination(state, blocker_idx, combat_hex, dest) {
            if cost <= available_damage {
                destinations.push((dest, cost));
            }
        }
    }
    destinations.sort_by_key(|(dest, _)| (dest.q, dest.r));
    destinations
}

/// Compute PvP victory Fame awarded when `victor` forces `loser` to retreat (rulebook p. 12).
pub fn calculate_pvp_fame(victor: &PlayerState, loser: &PlayerState) -> u32 {
    if victor.level < loser.level {
        1 + 2 * (loser.level - victor.level)
    } else if victor.level == loser.level && victor.fame < loser.fame {
        1
    } else {
        0
    }
}

fn transfer_pvp_keep_if_captured(
    state: &mut GameState,
    combat_hex_coord: HexCoord,
    victor_id: &PlayerId,
    loser_id: &PlayerId,
) -> bool {
    let should_transfer = state
        .map
        .hexes
        .get(&combat_hex_coord.key())
        .and_then(|hex| hex.site.as_ref())
        .is_some_and(|site| {
            movement::is_ownable_fortified_site(state, site)
                && site.is_conquered
                && site.owner.as_ref() == Some(loser_id)
        });
    if !should_transfer {
        return false;
    }
    if let Some(hex) = state.map.hexes.get_mut(&combat_hex_coord.key()) {
        if let Some(ref mut site) = hex.site {
            site.owner = Some(victor_id.clone());
            hex.shield_tokens = vec![victor_id.clone()];
            return true;
        }
    }
    false
}

/// Finalize PvP combat on Forced Retreat: award Fame, transfer captured Keep or ownable Mage Tower, clean up, emit outcome.
pub(crate) fn end_pvp_by_forced_retreat(
    state: &mut GameState,
    victor_idx: usize,
    loser_idx: usize,
) -> Vec<GameEvent> {
    let (aggressor_id, defender_id, combat_hex_coord) = {
        let Some(pvp) = state.pvp_combat.as_deref() else {
            return Vec::new();
        };
        (
            pvp.aggressor_id.clone(),
            pvp.defender_id.clone(),
            pvp.combat_hex_coord,
        )
    };
    let victor_id = state.players[victor_idx].id.clone();
    let loser_id = state.players[loser_idx].id.clone();
    let raw_fame = calculate_pvp_fame(&state.players[victor_idx], &state.players[loser_idx]);
    let fame_gained = crate::fame::award_fame(state, victor_idx, raw_fame);

    let keep_transferred =
        transfer_pvp_keep_if_captured(state, combat_hex_coord, &victor_id, &loser_id);
    finish_pvp_combat(state);

    vec![GameEvent::PvpCombatEnded {
        aggressor_id,
        defender_id,
        outcome: PvpCombatOutcome::VictoryByRetreat,
        victor_id: Some(victor_id),
        loser_id: Some(loser_id),
        fame_gained,
        aggressor_withdrew_to: None,
        keep_transferred,
    }]
}

/// Return the active `taunt_redirect_unit_id` if it points to an unwounded, non-locked-out
/// unit on `blocker_idx` whose PvP damage cost is affordable with `pending.remaining_damage`.
pub(crate) fn pvp_active_taunt_redirect_unit(
    state: &GameState,
    pvp: &PvpCombatState,
    blocker_idx: usize,
) -> Option<UnitInstanceId> {
    let pending = pvp.pending_attack.as_ref()?;
    let taunt_uid = pending.taunt_redirect_unit_id.as_ref()?;
    let blocker = state.players.get(blocker_idx)?;
    let unit_idx = blocker.units.iter().position(|u| u.instance_id == *taunt_uid)?;
    let unit = &blocker.units[unit_idx];
    if unit.wounded
        || unit.used_resistance_this_combat
        || !matches!(unit.state, UnitState::Ready | UnitState::Spent)
    {
        return None;
    }
    let cost = combat_resolution::pvp_unit_effective_damage_cost(
        state,
        blocker_idx,
        unit_idx,
        &pending.elements,
    )?;
    (cost > 0 && pending.remaining_damage >= cost).then(|| taunt_uid.clone())
}

/// Wound an opponent's unit due to a PvP special effect ("Destroy" → Wound, rulebook p. 12).
/// Honors `Banner of Fortitude` and emits `GameEvent::UnitWounded` to `state.event_buffer`.
pub(crate) fn pvp_wound_opponent_unit(
    state: &mut GameState,
    opponent_idx: usize,
    unit_instance_id: &UnitInstanceId,
) -> bool {
    let (unit_idx, unit_id, opponent_id) = {
        let Some(opponent) = state.players.get(opponent_idx) else {
            return false;
        };
        let Some(idx) = opponent
            .units
            .iter()
            .position(|u| u.instance_id == *unit_instance_id && !u.wounded)
        else {
            return false;
        };
        (idx, opponent.units[idx].unit_id.clone(), opponent.id.clone())
    };

    if crate::action_pipeline::try_negate_wound_with_fortitude(
        state,
        opponent_idx,
        unit_instance_id,
    ) {
        state.players[opponent_idx].units[unit_idx].used_resistance_this_combat = true;
        return false;
    }
    state.players[opponent_idx].units[unit_idx].wounded = true;
    state.event_buffer.push(GameEvent::UnitWounded {
        player_id: opponent_id,
        unit_id,
    });
    true
}

/// Subtract one unit's elemental contribution from the pending PvP attack (unit stays `Spent`).
pub(crate) fn deduct_pvp_unit_contribution(
    state: &mut GameState,
    unit_instance_id: &UnitInstanceId,
) -> Option<ElementalValues> {
    let pvp = state.pvp_combat.as_deref_mut()?;
    if pvp.sub_phase != PvpSubPhase::Block {
        return None;
    }
    let pending = pvp.pending_attack.as_mut()?;
    let contrib = pending
        .contributions
        .iter_mut()
        .find(|c| c.unit_instance_id == *unit_instance_id && !c.prevented)?;
    let deducted = contrib.elements;
    contrib.prevented = true;
    pending.elements = combat_resolution::subtract_elements(&pending.elements, &deducted);
    let new_total = pending.elements.total();
    pending.total_attack = new_total;
    pending.remaining_damage = new_total;
    Some(deducted)
}

/// Sentinel target ID for the opponent hero's unprevented portion of `pending_attack`
/// in PvP target pickers such as *Dodge and Weave*.
pub(crate) const PVP_HERO_ATTACK_TARGET: &str = "pvp_hero_attack";

/// Adjust the opponent hero's portion of `pending_attack` during PvP `Block`
/// (never deducting from unprevented unit contributions).
pub(crate) fn adjust_pvp_hero_pending_attack(
    state: &mut GameState,
    attack_change: i32,
    attack_minimum: u32,
) {
    let Some(pvp) = state.pvp_combat.as_deref_mut() else {
        return;
    };
    if pvp.sub_phase != PvpSubPhase::Block {
        return;
    }
    let Some(pending) = pvp.pending_attack.as_mut() else {
        return;
    };
    let mut unit_elements = ElementalValues::default();
    for contrib in &pending.contributions {
        if !contrib.prevented {
            unit_elements = combat_resolution::add_elements(&unit_elements, &contrib.elements);
        }
    }
    let mut hero_elements = combat_resolution::subtract_elements(&pending.elements, &unit_elements);
    let current_total = hero_elements.total();
    if current_total == 0 && attack_change < 0 {
        return;
    }
    if attack_change < 0 {
        let target_total = (current_total as i32 + attack_change).max(attack_minimum as i32) as u32;
        let mut to_remove = current_total.saturating_sub(target_total);
        let mut removed = ElementalValues::default();
        for (src, dst) in [
            (&mut hero_elements.physical, &mut removed.physical),
            (&mut hero_elements.fire, &mut removed.fire),
            (&mut hero_elements.ice, &mut removed.ice),
            (&mut hero_elements.cold_fire, &mut removed.cold_fire),
        ] {
            let take = (*src).min(to_remove);
            *src -= take;
            *dst += take;
            to_remove -= take;
        }
        pending.elements = combat_resolution::subtract_elements(&pending.elements, &removed);
    } else if attack_change > 0 {
        pending.elements.physical = pending
            .elements
            .physical
            .saturating_add(attack_change as u32);
    }
    let new_total = pending.elements.total();
    pending.total_attack = new_total;
    pending.remaining_damage = new_total;
}

/// Adjust a contributing unit's elemental contribution in `pending_attack` during `Block`.
pub(crate) fn adjust_pvp_unit_pending_attack(
    state: &mut GameState,
    unit_instance_id: &UnitInstanceId,
    attack_change: i32,
    attack_minimum: u32,
) {
    let Some(pvp) = state.pvp_combat.as_deref_mut() else {
        return;
    };
    if pvp.sub_phase != PvpSubPhase::Block {
        return;
    }
    let Some(pending) = pvp.pending_attack.as_mut() else {
        return;
    };
    let Some(contrib) = pending
        .contributions
        .iter_mut()
        .find(|c| c.unit_instance_id == *unit_instance_id && !c.prevented)
    else {
        return;
    };
    if attack_change < 0 {
        let current_total = contrib.elements.total();
        let target_total = (current_total as i32 + attack_change).max(attack_minimum as i32) as u32;
        let mut to_remove = current_total.saturating_sub(target_total);
        let mut removed = ElementalValues::default();
        for (src, dst) in [
            (&mut contrib.elements.physical, &mut removed.physical),
            (&mut contrib.elements.fire, &mut removed.fire),
            (&mut contrib.elements.ice, &mut removed.ice),
            (&mut contrib.elements.cold_fire, &mut removed.cold_fire),
        ] {
            let take = (*src).min(to_remove);
            *src -= take;
            *dst += take;
            to_remove -= take;
        }
        pending.elements = combat_resolution::subtract_elements(&pending.elements, &removed);
    } else if attack_change > 0 {
        let add = attack_change as u32;
        contrib.elements.physical = contrib.elements.physical.saturating_add(add);
        pending.elements.physical = pending.elements.physical.saturating_add(add);
    }
    let new_total = pending.elements.total();
    pending.total_attack = new_total;
    pending.remaining_damage = new_total;
}

fn element_slot_mut(pool: &mut ElementalValues, elem: Element) -> &mut u32 {
    match elem {
        Element::Physical => &mut pool.physical,
        Element::Fire => &mut pool.fire,
        Element::Ice => &mut pool.ice,
        Element::ColdFire => &mut pool.cold_fire,
    }
}

fn convert_element_pool(pool: &mut ElementalValues, from: Element, to: Element) {
    let amount = {
        let src = element_slot_mut(pool, from);
        let a = *src;
        *src = 0;
        a
    };
    if amount > 0 {
        let dst = element_slot_mut(pool, to);
        *dst = dst.saturating_add(amount);
    }
}

/// Convert `from` attack element to `to` on `pending_attack` and its non-prevented contributions.
pub(crate) fn convert_pvp_pending_attack_element(
    state: &mut GameState,
    from: Element,
    to: Element,
) {
    let Some(pvp) = state.pvp_combat.as_deref_mut() else {
        return;
    };
    if pvp.sub_phase != PvpSubPhase::Block {
        return;
    }
    let Some(pending) = pvp.pending_attack.as_mut() else {
        return;
    };
    convert_element_pool(&mut pending.elements, from, to);
    for c in &mut pending.contributions {
        if !c.prevented {
            convert_element_pool(&mut c.elements, from, to);
        }
    }
}

/// PvP `ScalingFactor::PerEnemy` (rulebook p. 12): unique opponent Ready unwounded units
/// unioned with opponent units contributing to the current attack or block, plus 1 for the Hero.
pub fn pvp_enemy_count(state: &GameState, player_idx: usize) -> u32 {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return 0;
    };
    let Some(opp_idx) = pvp_opponent_idx(pvp, player_idx) else {
        return 0;
    };
    let opp = &state.players[opp_idx];
    let mut ids = BTreeSet::new();
    for unit in &opp.units {
        if unit.state == UnitState::Ready && !unit.wounded {
            ids.insert(unit.instance_id.as_str());
        }
    }
    let opp_is_attacker = pvp.current_attacker_id.as_ref() == Some(&opp.id);
    if opp_is_attacker {
        if let Some(pending) = pvp.pending_attack.as_ref() {
            for c in &pending.contributions {
                if !c.prevented {
                    ids.insert(c.unit_instance_id.as_str());
                }
            }
        }
        if pvp.sub_phase == PvpSubPhase::Attack {
            for uid in &pvp.current_attack_unit_ids {
                ids.insert(uid.as_str());
            }
        }
    } else if pvp.sub_phase == PvpSubPhase::Block {
        for uid in &pvp.current_block_unit_ids {
            ids.insert(uid.as_str());
        }
    }
    ids.len() as u32 + 1
}

/// Whether `player_idx` reduced the most recent PvP attack to 0 damage.
pub(crate) fn pvp_blocked_successfully(state: &GameState, player_idx: usize) -> bool {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return false;
    };
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    pvp.last_block_reduced_to_zero_by.as_ref() == Some(&player.id)
}

/// Cumulative blocked enemy count for `player_idx` across successful PvP blocks.
pub(crate) fn pvp_blocked_enemy_count(state: &GameState, player_idx: usize) -> u32 {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return 0;
    };
    let Some(player) = state.players.get(player_idx) else {
        return 0;
    };
    pvp.blocked_enemy_counts_by_player
        .get(&player.id)
        .copied()
        .unwrap_or(0)
}

/// Unwounded opponent units eligible for `Disease` (*Cure* powered) in PvP.
pub(crate) fn pvp_disease_eligible_unit_ids(
    state: &GameState,
    player_idx: usize,
) -> Vec<UnitInstanceId> {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return Vec::new();
    };
    let Some(opp_idx) = pvp_opponent_idx(pvp, player_idx) else {
        return Vec::new();
    };
    let player_id = &state.players[player_idx].id;
    let Some(recorded) = pvp.blocked_units_by_player.get(player_id) else {
        return Vec::new();
    };
    let opp = &state.players[opp_idx];
    recorded
        .iter()
        .filter(|uid| opp.units.iter().any(|u| u.instance_id == **uid && !u.wounded))
        .cloned()
        .collect()
}

/// Non-prevented contributing opponent units eligible for `PossessEnemy` / `WingsOfNight` in PvP `Block`.
pub(crate) fn pvp_preventable_contributing_unit_ids(
    state: &GameState,
    player_idx: usize,
) -> Vec<String> {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return Vec::new();
    };
    if pvp.phase == PvpCombatPhase::DefenderAttendance || pvp.sub_phase != PvpSubPhase::Block {
        return Vec::new();
    }
    let (_, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
    if player_idx != blocker_idx {
        return Vec::new();
    }
    pvp.pending_attack
        .as_ref()
        .map(|pending| {
            pending
                .contributions
                .iter()
                .filter(|c| !c.prevented)
                .map(|c| c.unit_instance_id.as_str().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Returns `None` if `uid` is not on `owner_idx`'s roster, `Some(false)` if
/// `excluded_resistance` is `None`, or `Some(has_resistance)` otherwise.
pub(crate) fn pvp_unit_has_excluded_resistance(
    state: &GameState,
    owner_idx: usize,
    uid: &UnitInstanceId,
    excluded_resistance: Option<ResistanceElement>,
) -> Option<bool> {
    let unit_idx = state
        .players
        .get(owner_idx)?
        .units
        .iter()
        .position(|u| u.instance_id == *uid)?;
    let Some(excluded) = excluded_resistance else {
        return Some(false);
    };
    Some(
        combat_resolution::pvp_effective_unit_resistances(state, owner_idx, unit_idx)
            .contains(&excluded),
    )
}

/// Opponent units targetable by `Know Your Prey` in PvP (unwounded units with resistances,
/// or any unwounded opponent unit during `RangedSiege + Block` when Swiftness/element can be stripped).
pub(crate) fn pvp_know_your_prey_targets(
    state: &GameState,
    player_idx: usize,
) -> Vec<String> {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return Vec::new();
    };
    let Some(opp_idx) = pvp_opponent_idx(pvp, player_idx) else {
        return Vec::new();
    };
    let (_, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
    let in_block = pvp.sub_phase == PvpSubPhase::Block && player_idx == blocker_idx;
    let can_strip_swift = in_block && pvp.phase == PvpCombatPhase::RangedSiege && !pvp.swiftness_removed;
    let can_convert_elem = in_block
        && pvp.pending_attack.as_ref().is_some_and(|a| {
            a.elements.fire > 0 || a.elements.ice > 0 || a.elements.cold_fire > 0
        });
    let mut ids: Vec<String> = state.players[opp_idx]
        .units
        .iter()
        .enumerate()
        .filter(|(idx, u)| {
            !u.wounded
                && !combat_resolution::pvp_effective_unit_resistances(state, opp_idx, *idx)
                    .is_empty()
        })
        .map(|(_, u)| u.instance_id.as_str().to_string())
        .collect();
    if can_strip_swift || can_convert_elem {
        ids.push(state.players[opp_idx].id.as_str().to_string());
    }
    ids
}

/// Resolve the effective resistance exclusion for a PvP `SelectCombatEnemy` source
/// (Red card / Red mana → Fire; Blue card / Blue mana → Ice).
/// Checks both printed colors for Ultimate Edition dual-color Advanced Actions.
pub(crate) fn pvp_effective_exclude_resistance(
    source_card_id: Option<&str>,
    source_unit_mana_cost: Option<BasicManaColor>,
    explicit: Option<ResistanceElement>,
) -> Option<ResistanceElement> {
    if source_unit_mana_cost == Some(BasicManaColor::Red)
        || source_card_id
            .is_some_and(|id| mk_data::cards::card_has_color(id, BasicManaColor::Red))
    {
        return Some(ResistanceElement::Fire);
    }
    if source_unit_mana_cost == Some(BasicManaColor::Blue)
        || source_card_id
            .is_some_and(|id| mk_data::cards::card_has_color(id, BasicManaColor::Blue))
    {
        return Some(ResistanceElement::Ice);
    }
    explicit
}

/// Instance IDs of PvP targets eligible for `SelectEnemyTemplate`.
pub(crate) fn pvp_select_enemy_eligible_ids(
    state: &GameState,
    player_idx: usize,
    template: &SelectEnemyTemplate,
    source_card_id: Option<&str>,
    source_unit_mana_cost: Option<BasicManaColor>,
) -> Vec<String> {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return Vec::new();
    };
    if pvp.phase == PvpCombatPhase::DefenderAttendance {
        return Vec::new();
    }
    let Some(opp_idx) = pvp_opponent_idx(pvp, player_idx) else {
        return Vec::new();
    };
    let (_, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
    let effective_exclude = pvp_effective_exclude_resistance(
        source_card_id,
        source_unit_mana_cost,
        template.exclude_resistance,
    );
    let is_fortified = is_pvp_fortified_for_player(state, pvp, player_idx);

    let unit_not_excluded = |uid: &UnitInstanceId| {
        effective_exclude.is_none()
            || pvp_unit_has_excluded_resistance(state, opp_idx, uid, effective_exclude)
                == Some(false)
    };

    if template.skip_attack {
        if pvp.sub_phase != PvpSubPhase::Block || player_idx != blocker_idx {
            return Vec::new();
        }
        if template.exclude_fortified && is_fortified {
            return Vec::new();
        }
        return pvp
            .pending_attack
            .as_ref()
            .map(|pending| {
                pending
                    .contributions
                    .iter()
                    .filter(|c| !c.prevented && unit_not_excluded(&c.unit_instance_id))
                    .map(|c| c.unit_instance_id.as_str().to_string())
                    .collect()
            })
            .unwrap_or_default();
    }

    if template.nullify_all_attack_abilities {
        if pvp.phase != PvpCombatPhase::RangedSiege
            || pvp.sub_phase != PvpSubPhase::Block
            || player_idx != blocker_idx
            || pvp.swiftness_removed
        {
            return Vec::new();
        }
        let Some(pending) = pvp.pending_attack.as_ref() else {
            return Vec::new();
        };
        let matching_units: Vec<String> = pending
            .contributions
            .iter()
            .filter(|c| !c.prevented && unit_not_excluded(&c.unit_instance_id))
            .map(|c| c.unit_instance_id.as_str().to_string())
            .collect();
        if !matching_units.is_empty() {
            return vec![matching_units[0].clone()];
        }
        if pending.hero_contributed {
            return vec![state.players[opp_idx].id.as_str().to_string()];
        }
        return Vec::new();
    }

    if template.defeat_if_blocked {
        if pvp.sub_phase != PvpSubPhase::Block || player_idx != blocker_idx {
            return Vec::new();
        }
        return pvp
            .pending_attack
            .as_ref()
            .map(|pending| {
                pending
                    .contributions
                    .iter()
                    .filter(|c| {
                        !c.prevented
                            && state.players[opp_idx]
                                .units
                                .iter()
                                .any(|u| u.instance_id == c.unit_instance_id && !u.wounded)
                            && unit_not_excluded(&c.unit_instance_id)
                    })
                    .map(|c| c.unit_instance_id.as_str().to_string())
                    .collect()
            })
            .unwrap_or_default();
    }

    if template.exclude_fortified && is_fortified {
        return Vec::new();
    }

    let ids: Vec<String> = state.players[opp_idx]
        .units
        .iter()
        .filter(|u| !u.wounded && unit_not_excluded(&u.instance_id))
        .map(|u| u.instance_id.as_str().to_string())
        .collect();
    if ids.is_empty() && template.nullify_fortified && is_fortified {
        return vec![state.players[opp_idx].id.as_str().to_string()];
    }
    ids
}

/// Whether `template` has at least one eligible PvP target for `player_idx`.
pub(crate) fn pvp_select_enemy_has_target(
    state: &GameState,
    player_idx: usize,
    template: &SelectEnemyTemplate,
    source_card_id: Option<&str>,
    source_unit_mana_cost: Option<BasicManaColor>,
) -> bool {
    !pvp_select_enemy_eligible_ids(
        state,
        player_idx,
        template,
        source_card_id,
        source_unit_mana_cost,
    )
    .is_empty()
}

/// Apply `SelectEnemyTemplate` effects in PvP against a chosen opponent unit (or attack sentinel).
pub(crate) fn apply_pvp_select_enemy_effects(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &Option<UnitInstanceId>,
    card_id: Option<&CardId>,
    unit_mana_cost: Option<BasicManaColor>,
    target_id: &str,
    template: &SelectEnemyTemplate,
) -> Result<(), ApplyError> {
    let (opp_idx, sub_phase) = {
        let pvp = state
            .pvp_combat
            .as_deref()
            .ok_or_else(|| ApplyError::InternalError("PvP SelectCombatEnemy: no PvP combat".into()))?;
        let opp_idx = pvp_opponent_idx(pvp, player_idx).ok_or_else(|| {
            ApplyError::InternalError("PvP SelectCombatEnemy: player not in PvP combat".into())
        })?;
        (opp_idx, pvp.sub_phase)
    };

    let player_id = state.players[player_idx].id.clone();
    let effective_exclude = pvp_effective_exclude_resistance(
        card_id.map(CardId::as_str),
        unit_mana_cost,
        template.exclude_resistance,
    );

    let source = if let Some(uid) = unit_instance_id {
        let unit_idx = state.players[player_idx]
            .units
            .iter()
            .position(|u| u.instance_id == *uid)
            .unwrap_or(0) as u32;
        ModifierSource::Unit {
            unit_index: unit_idx,
            player_id: player_id.clone(),
        }
    } else {
        ModifierSource::Card {
            card_id: card_id
                .cloned()
                .unwrap_or_else(|| CardId::from(PVP_SELECT_COMBAT_ENEMY_CARD_ID)),
            player_id: player_id.clone(),
        }
    };

    let push_mod = |state: &mut GameState, effect: ModifierEffect| {
        modifiers::push_modifier(
            state,
            player_idx,
            MOD_PVP_SELECT_ENEMY,
            source.clone(),
            ModifierDuration::Combat,
            ModifierScope::OneEnemy {
                enemy_id: target_id.to_string(),
            },
            effect,
        );
    };

    let target_uid = UnitInstanceId::from(target_id);

    if template.nullify_all_attack_abilities {
        set_pvp_swiftness_removed(state);
        return Ok(());
    }

    if template.skip_attack {
        deduct_pvp_unit_contribution(state, &target_uid);
        if template.remove_fire_resistance {
            push_mod(state, ModifierEffect::RemoveFireResistance);
        }
        if template.armor_change != 0 {
            push_mod(
                state,
                ModifierEffect::EnemyStat {
                    stat: ModEnemyStat::Armor,
                    amount: template.armor_change,
                    minimum: template.armor_minimum.max(1),
                    attack_index: None,
                    per_resistance: false,
                    fortified_amount: template.fortified_armor_change,
                    exclude_resistance: effective_exclude,
                },
            );
        }
        return Ok(());
    }

    if template.defeat {
        pvp_wound_opponent_unit(state, opp_idx, &target_uid);
    }

    if template.armor_per_resistance {
        let num_resists = state.players[opp_idx]
            .units
            .iter()
            .position(|u| u.instance_id == target_uid)
            .map(|idx| combat_resolution::pvp_effective_unit_resistances(state, opp_idx, idx).len() as i32)
            .unwrap_or(0);
        let effective_armor_change = template.armor_change * num_resists;
        if effective_armor_change != 0 {
            push_mod(
                state,
                ModifierEffect::EnemyStat {
                    stat: ModEnemyStat::Armor,
                    amount: effective_armor_change,
                    minimum: template.armor_minimum.max(1),
                    attack_index: None,
                    per_resistance: true,
                    fortified_amount: None,
                    exclude_resistance: effective_exclude,
                },
            );
        }
    } else if template.armor_change != 0 || template.fortified_armor_change.is_some() {
        push_mod(
            state,
            ModifierEffect::EnemyStat {
                stat: ModEnemyStat::Armor,
                amount: template.armor_change,
                minimum: template.armor_minimum.max(1),
                attack_index: None,
                per_resistance: false,
                fortified_amount: template.fortified_armor_change,
                exclude_resistance: effective_exclude,
            },
        );
    }

    if template.attack_change != 0 {
        if sub_phase == PvpSubPhase::Block {
            adjust_pvp_unit_pending_attack(
                state,
                &target_uid,
                template.attack_change,
                template.attack_minimum,
            );
        }
        push_mod(
            state,
            ModifierEffect::EnemyStat {
                stat: ModEnemyStat::Attack,
                amount: template.attack_change,
                minimum: template.attack_minimum,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: effective_exclude,
            },
        );
    }

    if template.damage_redirect_from_unit && sub_phase == PvpSubPhase::Block {
        if let Some(uid) = unit_instance_id {
            if let Some(pending) = state.pvp_combat.as_deref_mut().and_then(|p| p.pending_attack.as_mut()) {
                let is_contributor = pending
                    .contributions
                    .iter()
                    .any(|c| c.unit_instance_id == target_uid && !c.prevented);
                if is_contributor {
                    pending.taunt_redirect_unit_id = Some(uid.clone());
                }
            }
        }
    }

    if template.nullify_fortified {
        push_mod(
            state,
            ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Fortified),
                ignore_arcane_immunity: false,
            },
        );
    }
    if template.remove_resistances {
        push_mod(state, ModifierEffect::RemoveResistances);
    }
    if template.remove_fire_resistance {
        push_mod(state, ModifierEffect::RemoveFireResistance);
    }
    if template.defeat_if_blocked {
        push_mod(state, ModifierEffect::DefeatIfBlocked);
    }

    if template.bundled_ranged_attack > 0 {
        let (unit_bonus, atk_mod) = unit_instance_id
            .as_ref()
            .map(|uid| {
                let unit_idx = state.players[player_idx]
                    .units
                    .iter()
                    .position(|u| u.instance_id == *uid);
                let bonus = crate::select_enemy::compute_unit_combat_bonuses(
                    state,
                    player_idx,
                    unit_idx,
                    uid,
                )
                .0;
                let mod_info = unit_idx.and_then(|idx| {
                    combat_resolution::pvp_unit_attack_modifier(state, player_idx, idx)
                });
                (bonus, mod_info)
            })
            .unwrap_or((0, None));
        let leadership_bonus = modifiers::consume_leadership_bonus(
            state,
            player_idx,
            mk_types::modifier::LeadershipBonusType::RangedAttack,
        );
        let mut boosted = (template.bundled_ranged_attack as i32 + unit_bonus + leadership_bonus).max(0);
        if let Some((delta, floor)) = atk_mod {
            boosted = (boosted + delta).max(floor as i32);
        }
        let boosted = boosted as u32;
        if boosted > 0 {
            if let Some(options) = crate::effect_queue::bow_transformation_options(
                state,
                player_idx,
                boosted,
                CombatType::Ranged,
                Element::Physical,
            ) {
                if let Some(uid) = unit_instance_id {
                    crate::select_enemy::record_unit_attack_or_block(state, player_idx, uid);
                }
                state.players[player_idx].pending.active = Some(ActivePending::Choice(
                    mk_types::pending::PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: unit_instance_id.clone(),
                        options,
                        continuation: Vec::new(),
                        movement_bonus_applied: false,
                        resolution: mk_types::pending::ChoiceResolution::Standard,
                    },
                ));
            } else {
                let pre_acc = state.players[player_idx].combat_accumulator.attack;
                crate::combat::apply_attack_with_modifiers(
                    state,
                    player_idx,
                    boosted,
                    CombatType::Ranged,
                    Element::Physical,
                );
                let post_acc = state.players[player_idx].combat_accumulator.attack;
                if let Some(uid) = unit_instance_id {
                    let delta = combat_resolution::attack_accumulator_delta(&pre_acc, &post_acc);
                    record_pvp_unit_attack_delta(state, uid, delta);
                    crate::select_enemy::record_unit_attack_or_block(state, player_idx, uid);
                }
            }
        }
    }

    Ok(())
}

/// Apply `Burning Shield` (Destroy) or `Shield Bash` (Armor reduction) to a chosen unit
/// in PvP, continuing any remaining `Burning Shield` destroys before chaining any deferred
/// `Shield Bash` choice against remaining unwounded units.
pub(crate) struct PvpBlockEffectTargetArgs<'a> {
    pub kind: PvpBlockEffectTargetKind,
    pub eligible_unit_ids: &'a [UnitInstanceId],
    pub candidate_unit_ids: &'a [UnitInstanceId],
    pub remaining_burning_destroys: u32,
    pub follow_up_shield_bash: Option<(u32, Vec<UnitInstanceId>)>,
}

pub(crate) fn resolve_pvp_block_effect_target(
    state: &mut GameState,
    player_idx: usize,
    args: PvpBlockEffectTargetArgs<'_>,
    choice_index: usize,
) -> Result<(), String> {
    let PvpBlockEffectTargetArgs {
        kind,
        eligible_unit_ids,
        candidate_unit_ids,
        remaining_burning_destroys,
        follow_up_shield_bash,
    } = args;
    let Some(target_uid) = eligible_unit_ids.get(choice_index) else {
        return Err("PvpBlockEffectTarget: invalid choice index".into());
    };
    let Some(opp_idx) = state
        .pvp_combat
        .as_deref()
        .and_then(|pvp| pvp_opponent_idx(pvp, player_idx))
    else {
        return Err("PvpBlockEffectTarget: no active PvP combat".into());
    };
    match kind {
        PvpBlockEffectTargetKind::BurningShieldWound => {
            pvp_wound_opponent_unit(state, opp_idx, target_uid);
            let mut remaining = remaining_burning_destroys;
            while remaining > 0 {
                let remaining_units: Vec<UnitInstanceId> = eligible_unit_ids
                    .iter()
                    .filter(|uid| {
                        state.players[opp_idx]
                            .units
                            .iter()
                            .position(|u| u.instance_id == **uid && !u.wounded)
                            .is_some_and(|idx| {
                                !combat_resolution::pvp_effective_unit_resistances(
                                    state, opp_idx, idx,
                                )
                                .contains(&ResistanceElement::Fire)
                            })
                    })
                    .cloned()
                    .collect();
                if remaining_units.is_empty() {
                    break;
                } else if remaining_units.len() == 1 {
                    pvp_wound_opponent_unit(state, opp_idx, &remaining_units[0]);
                    remaining -= 1;
                } else {
                    let options = vec![CardEffect::Noop; remaining_units.len()];
                    state.players[player_idx].pending.active =
                        Some(ActivePending::Choice(PendingChoice {
                            card_id: Some(CardId::from(CARD_BURNING_SHIELD)),
                            skill_id: None,
                            unit_instance_id: None,
                            options,
                            continuation: Vec::new(),
                            movement_bonus_applied: false,
                            resolution: ChoiceResolution::PvpBlockEffectTarget {
                                kind: PvpBlockEffectTargetKind::BurningShieldWound,
                                eligible_unit_ids: remaining_units,
                                candidate_unit_ids: candidate_unit_ids.to_vec(),
                                remaining_burning_destroys: remaining - 1,
                                follow_up_shield_bash,
                            },
                        }));
                    return Ok(());
                }
            }
        }
        PvpBlockEffectTargetKind::ShieldBashArmor { excess } => {
            push_pvp_shield_bash_armor(state, player_idx, target_uid, excess);
        }
    }
    if let Some((excess, candidates)) = follow_up_shield_bash {
        let remaining: Vec<UnitInstanceId> = candidates
            .into_iter()
            .filter(|uid| {
                state.players[opp_idx]
                    .units
                    .iter()
                    .any(|u| u.instance_id == *uid && !u.wounded)
            })
            .collect();
        apply_or_prompt_pvp_shield_bash(state, player_idx, excess, remaining, candidate_unit_ids);
    }
    Ok(())
}

fn push_pvp_shield_bash_armor(
    state: &mut GameState,
    player_idx: usize,
    target_uid: &UnitInstanceId,
    excess: u32,
) {
    if excess == 0 {
        return;
    }
    let pid = state.players[player_idx].id.clone();
    modifiers::push_modifier(
        state,
        player_idx,
        MOD_PVP_SHIELD_BASH_ARMOR,
        ModifierSource::Card {
            card_id: CardId::from(CARD_SHIELD_BASH),
            player_id: pid,
        },
        ModifierDuration::Combat,
        ModifierScope::OneEnemy {
            enemy_id: target_uid.as_str().to_string(),
        },
        ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Armor,
            amount: -(excess as i32),
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: Some(ResistanceElement::Ice),
        },
    );
}

fn apply_or_prompt_pvp_shield_bash(
    state: &mut GameState,
    blocker_idx: usize,
    excess: u32,
    eligible: Vec<UnitInstanceId>,
    candidate_unit_ids: &[UnitInstanceId],
) {
    if excess == 0 || eligible.is_empty() {
        return;
    }
    if eligible.len() == 1 {
        push_pvp_shield_bash_armor(state, blocker_idx, &eligible[0], excess);
    } else {
        let options = vec![CardEffect::Noop; eligible.len()];
        state.players[blocker_idx].pending.active =
            Some(ActivePending::Choice(PendingChoice {
                card_id: Some(CardId::from(CARD_SHIELD_BASH)),
                skill_id: None,
                unit_instance_id: None,
                options,
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: ChoiceResolution::PvpBlockEffectTarget {
                    kind: PvpBlockEffectTargetKind::ShieldBashArmor { excess },
                    eligible_unit_ids: eligible,
                    candidate_unit_ids: candidate_unit_ids.to_vec(),
                    remaining_burning_destroys: 0,
                    follow_up_shield_bash: None,
                },
            }));
    }
}

fn resolve_pvp_block_specials(
    state: &mut GameState,
    blocker_idx: usize,
    attacker_idx: usize,
    phase: PvpCombatPhase,
    unprevented_ids: &[UnitInstanceId],
    excess: u32,
) {
    let blocker_id = state.players[blocker_idx].id.clone();

    // 1. DefeatIfBlocked (e.g. Delphana Masters Red mana): remove modifiers & wound non-Fire-resistant units.
    let mut defeat_targets = Vec::new();
    let mut kept_mods = Vec::with_capacity(state.active_modifiers.len());
    for m in state.active_modifiers.drain(..) {
        if m.created_by_player_id == blocker_id
            && matches!(m.effect, ModifierEffect::DefeatIfBlocked)
        {
            if let ModifierScope::OneEnemy { ref enemy_id } = m.scope {
                let uid = UnitInstanceId::from(enemy_id.as_str());
                if unprevented_ids.contains(&uid) {
                    defeat_targets.push(uid);
                    continue;
                }
            }
        }
        kept_mods.push(m);
    }
    state.active_modifiers = kept_mods;
    for uid in defeat_targets {
        let eligible = state.players[attacker_idx]
            .units
            .iter()
            .position(|u| u.instance_id == uid && !u.wounded)
            .is_some_and(|idx| {
                !combat_resolution::pvp_effective_unit_resistances(state, attacker_idx, idx)
                    .contains(&ResistanceElement::Fire)
            });
        if eligible {
            pvp_wound_opponent_unit(state, attacker_idx, &uid);
        }
    }

    // 2. BurningShieldActive: consume all for blocker_idx.
    let mut burning_shields = Vec::new();
    let mut remaining_mods = Vec::with_capacity(state.active_modifiers.len());
    for m in state.active_modifiers.drain(..) {
        if m.created_by_player_id == blocker_id {
            if let ModifierEffect::BurningShieldActive {
                mode, attack_value, ..
            } = m.effect
            {
                burning_shields.push((mode, attack_value));
                continue;
            }
        }
        remaining_mods.push(m);
    }
    state.active_modifiers = remaining_mods;

    let mut burning_destroy_count: u32 = 0;
    for (mode, attack_value) in burning_shields {
        match mode {
            BurningShieldMode::Attack => {
                if phase == PvpCombatPhase::Melee {
                    crate::combat::apply_attack_with_modifiers(
                        state,
                        blocker_idx,
                        attack_value,
                        CombatType::Melee,
                        Element::Fire,
                    );
                } else if let Some(pvp) = state.pvp_combat.as_deref_mut() {
                    let entry = pvp
                        .deferred_melee_attacks
                        .entry(blocker_id.clone())
                        .or_default();
                    entry.fire = entry.fire.saturating_add(attack_value);
                }
            }
            BurningShieldMode::Destroy => {
                burning_destroy_count = burning_destroy_count.saturating_add(1);
            }
        }
    }

    let mut prompt_burning: Option<(Vec<UnitInstanceId>, u32)> = None;
    while burning_destroy_count > 0 {
        let eligible: Vec<UnitInstanceId> = unprevented_ids
            .iter()
            .filter(|uid| {
                state.players[attacker_idx]
                    .units
                    .iter()
                    .position(|u| u.instance_id == **uid && !u.wounded)
                    .is_some_and(|idx| {
                        !combat_resolution::pvp_effective_unit_resistances(
                            state,
                            attacker_idx,
                            idx,
                        )
                        .contains(&ResistanceElement::Fire)
                    })
            })
            .cloned()
            .collect();
        if eligible.is_empty() {
            break;
        } else if eligible.len() == 1 {
            pvp_wound_opponent_unit(state, attacker_idx, &eligible[0]);
            burning_destroy_count -= 1;
        } else {
            prompt_burning = Some((eligible, burning_destroy_count - 1));
            break;
        }
    }

    // 3. ShieldBashArmorReduction: persistent across combat; fires on excess > 0.
    let has_shield_bash = modifiers::modifiers_for(
        &state.active_modifiers,
        modifiers::ModifierTarget::Player(&blocker_id),
    )
    .any(|m| matches!(m.effect, ModifierEffect::ShieldBashArmorReduction));
    let shield_bash_eligible: Vec<UnitInstanceId> = if has_shield_bash && excess > 0 {
        unprevented_ids
            .iter()
            .filter(|uid| {
                state.players[attacker_idx]
                    .units
                    .iter()
                    .position(|u| u.instance_id == **uid && !u.wounded)
                    .is_some_and(|idx| {
                        !combat_resolution::pvp_effective_unit_resistances(
                            state,
                            attacker_idx,
                            idx,
                        )
                        .contains(&ResistanceElement::Ice)
                    })
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    if let Some((burning_eligible, remaining_burning_destroys)) = prompt_burning {
        let follow_up_shield_bash = (!shield_bash_eligible.is_empty())
            .then_some((excess, shield_bash_eligible));
        let options = vec![CardEffect::Noop; burning_eligible.len()];
        state.players[blocker_idx].pending.active =
            Some(ActivePending::Choice(PendingChoice {
                card_id: Some(CardId::from(CARD_BURNING_SHIELD)),
                skill_id: None,
                unit_instance_id: None,
                options,
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: ChoiceResolution::PvpBlockEffectTarget {
                    kind: PvpBlockEffectTargetKind::BurningShieldWound,
                    eligible_unit_ids: burning_eligible,
                    candidate_unit_ids: unprevented_ids.to_vec(),
                    remaining_burning_destroys,
                    follow_up_shield_bash,
                },
            }));
    } else {
        apply_or_prompt_pvp_shield_bash(
            state,
            blocker_idx,
            excess,
            shield_bash_eligible,
            unprevented_ids,
        );
    }
}

fn remove_untriggered_burning_shields(state: &mut GameState, blocker_id: &PlayerId) {
    state.active_modifiers.retain(|m| {
        !(m.created_by_player_id == *blocker_id
            && matches!(m.effect, ModifierEffect::BurningShieldActive { .. }))
    });
}

/// Apply matching `HeroDamageReduction` modifiers when entering `AssignDamage`.
/// Returns `true` if `remaining_damage` dropped to `0` and `AssignDamage` should be skipped.
fn apply_pvp_hero_damage_reduction(
    state: &mut GameState,
    blocker_idx: usize,
    attack_elements: &ElementalValues,
    remaining_damage: &mut u32,
) -> bool {
    let blocker_id = state.players[blocker_idx].id.clone();
    let matches_any = |elements: &[Element]| {
        (attack_elements.physical > 0 && elements.contains(&Element::Physical))
            || (attack_elements.fire > 0 && elements.contains(&Element::Fire))
            || (attack_elements.ice > 0 && elements.contains(&Element::Ice))
            || (attack_elements.cold_fire > 0 && elements.contains(&Element::ColdFire))
    };
    while *remaining_damage > 0 {
        let found = state.active_modifiers.iter().enumerate().find_map(|(idx, m)| {
            if !modifiers::modifier_applies_to_player(m, &blocker_id) {
                return None;
            }
            if let ModifierEffect::HeroDamageReduction { amount, elements } = &m.effect {
                if matches_any(elements) {
                    return Some((idx, (*amount).max(0) as u32));
                }
            }
            None
        });
        let Some((idx, reduction)) = found else {
            break;
        };
        state.active_modifiers.remove(idx);
        *remaining_damage = remaining_damage.saturating_sub(reduction);
    }
    *remaining_damage == 0
}

/// Enumerate legal actions during PvP `AssignDamage` (attacker chooses damage allocation).
pub(crate) fn enumerate_pvp_assign_damage(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
    actions: &mut Vec<LegalAction>,
) {
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return;
    };
    if pvp.phase == PvpCombatPhase::DefenderAttendance
        || pvp.sub_phase != PvpSubPhase::AssignDamage
    {
        return;
    }
    let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
    if player_idx != attacker_idx {
        return;
    }
    let Some(pending) = pvp.pending_attack.as_ref() else {
        return;
    };
    if let Some(taunt_uid) = pvp_active_taunt_redirect_unit(state, pvp, blocker_idx) {
        actions.push(LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: taunt_uid,
        });
        if crate::legal_actions::is_active_player(state, player_idx) && undo.can_undo() {
            actions.push(LegalAction::Undo);
        }
        return;
    }
    let blocker = &state.players[blocker_idx];

    if blocker.armor > 0 && pending.remaining_damage >= blocker.armor {
        actions.push(LegalAction::AssignPvpDamageToHero);
    }

    for (unit_idx, unit) in blocker.units.iter().enumerate() {
        if unit.wounded
            || unit.used_resistance_this_combat
            || !matches!(unit.state, UnitState::Ready | UnitState::Spent)
        {
            continue;
        }
        if combat_resolution::pvp_unit_effective_damage_cost(
            state,
            blocker_idx,
            unit_idx,
            &pending.elements,
        )
        .is_some_and(|cost| cost > 0 && pending.remaining_damage >= cost)
        {
            actions.push(LegalAction::AssignPvpDamageToUnit {
                unit_instance_id: unit.instance_id.clone(),
            });
        }
    }

    if pvp.phase == PvpCombatPhase::Melee {
        if pending.remaining_damage >= PVP_ARTIFACT_STEAL_COST {
            for (card_id, location, unit_instance_id) in
                stealable_pvp_artifacts(state, blocker_idx)
            {
                actions.push(LegalAction::StealPvpArtifact {
                    card_id,
                    location,
                    unit_instance_id,
                });
            }
        }
        for (destination, cost) in valid_retreat_destinations(
            state,
            blocker_idx,
            pvp.combat_hex_coord,
            pending.remaining_damage,
        ) {
            actions.push(LegalAction::ForcePvpRetreat { destination, cost });
        }
    }

    actions.push(LegalAction::EndCombatPhase);
    if crate::legal_actions::is_active_player(state, player_idx) && undo.can_undo() {
        actions.push(LegalAction::Undo);
    }
}

/// Apply `LegalAction::AssignPvpDamageToHero`.
pub fn apply_assign_pvp_damage_to_hero(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let (attacker_id, blocker_idx, blocker_id, blocker_armor, remaining_damage) = {
        let pvp = state.pvp_combat.as_deref().ok_or_else(|| {
            ApplyError::InternalError("AssignPvpDamageToHero: no active PvP combat".into())
        })?;
        if pvp.phase == PvpCombatPhase::DefenderAttendance
            || pvp.sub_phase != PvpSubPhase::AssignDamage
        {
            return Err(ApplyError::InternalError(
                "AssignPvpDamageToHero: not in PvP AssignDamage sub-phase".into(),
            ));
        }
        let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
        if player_idx != attacker_idx {
            return Err(ApplyError::InternalError(
                "AssignPvpDamageToHero: not the current PvP attacker".into(),
            ));
        }
        let pending = pvp.pending_attack.as_ref().ok_or_else(|| {
            ApplyError::InternalError("AssignPvpDamageToHero: no pending PvP attack".into())
        })?;
        if pvp_active_taunt_redirect_unit(state, pvp, blocker_idx).is_some() {
            return Err(ApplyError::InternalError(
                "AssignPvpDamageToHero: damage must be assigned to Taunt unit first".into(),
            ));
        }
        (
            state.players[attacker_idx].id.clone(),
            blocker_idx,
            state.players[blocker_idx].id.clone(),
            state.players[blocker_idx].armor,
            pending.remaining_damage,
        )
    };

    if blocker_armor == 0 || remaining_damage < blocker_armor {
        return Err(ApplyError::InternalError(format!(
            "AssignPvpDamageToHero: insufficient damage ({remaining_damage} < armor {blocker_armor})"
        )));
    }

    state
        .pvp_combat
        .as_deref_mut()
        .expect("validated above")
        .pending_attack
        .as_mut()
        .expect("validated above")
        .remaining_damage -= blocker_armor;

    // Mist Form powered (`WOUND_IMMUNITY_ACTIVE`) ignores the first Wound.
    if state.players[blocker_idx]
        .flags
        .contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE)
    {
        state.players[blocker_idx]
            .flags
            .remove(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: vec![GameEvent::PvpDamageAssigned {
                attacker_id,
                blocker_id,
                damage: blocker_armor,
                target_unit_id: None,
                wounds: 0,
                fortitude_negated: false,
                knocked_out: false,
            }],
        });
    }

    // Cloak of Shielding (`IgnoreNextWound`) ignores strictly one Wound.
    if let Some(mod_id) = combat_resolution::find_ignore_next_wound_modifier(
        &state.active_modifiers,
        &blocker_id,
    ) {
        state.active_modifiers.retain(|m| m.id != mod_id);
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: vec![GameEvent::PvpDamageAssigned {
                attacker_id,
                blocker_id,
                damage: blocker_armor,
                target_unit_id: None,
                wounds: 0,
                fortitude_negated: false,
                knocked_out: false,
            }],
        });
    }

    let wounds_to_hand = {
        let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
        let entry = pvp
            .wounds_to_hand_by_player
            .entry(blocker_id.clone())
            .or_insert(0);
        *entry += 1;
        *entry
    };

    let (triggered, was_knocked_out) = {
        let blocker = &mut state.players[blocker_idx];
        crate::effect_queue::add_wounds_to_hand(blocker, 1);
        blocker.wounds_received_this_turn.hand += 1;
        let triggered = combat_resolution::is_knockout_triggered(
            wounds_to_hand,
            combat_resolution::printed_hand_limit(blocker),
        );
        let was_knocked_out = blocker.flags.contains(PlayerFlags::KNOCKED_OUT);
        if triggered {
            blocker.flags.insert(PlayerFlags::KNOCKED_OUT);
            if !was_knocked_out {
                crate::action_pipeline::discard_non_wounds_from_hand(blocker);
            }
        }
        (triggered, was_knocked_out)
    };
    if let Some(ref mut pile) = state.wound_pile_count {
        *pile = pile.saturating_sub(1);
    }

    let newly_knocked_out = triggered && !was_knocked_out;
    if newly_knocked_out {
        // Discarding the blocker's private hand reveals card count (and any stolen Artifacts
        // via StealPvpArtifact), so the aggressor must not undo past this reveal.
        undo_stack.set_checkpoint();
    }

    crate::effect_queue::process_rush_of_adrenaline_on_wound(
        state,
        blocker_idx,
        1,
        Some(undo_stack),
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::PvpDamageAssigned {
            attacker_id,
            blocker_id,
            damage: blocker_armor,
            target_unit_id: None,
            wounds: 1,
            fortitude_negated: false,
            knocked_out: newly_knocked_out,
        }],
    })
}

/// Apply `LegalAction::AssignPvpDamageToUnit`.
pub fn apply_assign_pvp_damage_to_unit(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    let (attacker_id, blocker_idx, blocker_id, attack_elements, remaining_damage) = {
        let pvp = state.pvp_combat.as_deref().ok_or_else(|| {
            ApplyError::InternalError("AssignPvpDamageToUnit: no active PvP combat".into())
        })?;
        if pvp.phase == PvpCombatPhase::DefenderAttendance
            || pvp.sub_phase != PvpSubPhase::AssignDamage
        {
            return Err(ApplyError::InternalError(
                "AssignPvpDamageToUnit: not in PvP AssignDamage sub-phase".into(),
            ));
        }
        let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
        if player_idx != attacker_idx {
            return Err(ApplyError::InternalError(
                "AssignPvpDamageToUnit: not the current PvP attacker".into(),
            ));
        }
        let pending = pvp.pending_attack.as_ref().ok_or_else(|| {
            ApplyError::InternalError("AssignPvpDamageToUnit: no pending PvP attack".into())
        })?;
        if let Some(taunt_uid) = pvp_active_taunt_redirect_unit(state, pvp, blocker_idx) {
            if taunt_uid != *unit_instance_id {
                return Err(ApplyError::InternalError(
                    "AssignPvpDamageToUnit: damage must be assigned to Taunt unit first".into(),
                ));
            }
        }
        (
            state.players[attacker_idx].id.clone(),
            blocker_idx,
            state.players[blocker_idx].id.clone(),
            pending.elements,
            pending.remaining_damage,
        )
    };

    let (unit_idx, unit_id) = {
        let blocker = &state.players[blocker_idx];
        let unit_idx = blocker
            .units
            .iter()
            .position(|u| u.instance_id == *unit_instance_id)
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "AssignPvpDamageToUnit: unit {} not found on blocker",
                    unit_instance_id.as_str()
                ))
            })?;
        let unit = &blocker.units[unit_idx];
        if unit.wounded
            || unit.used_resistance_this_combat
            || !matches!(unit.state, UnitState::Ready | UnitState::Spent)
        {
            return Err(ApplyError::InternalError(
                "AssignPvpDamageToUnit: unit is not eligible to receive PvP damage".into(),
            ));
        }
        (unit_idx, unit.unit_id.clone())
    };

    let cost = combat_resolution::pvp_unit_effective_damage_cost(
        state,
        blocker_idx,
        unit_idx,
        &attack_elements,
    )
    .ok_or_else(|| {
        ApplyError::InternalError("AssignPvpDamageToUnit: unknown unit definition".into())
    })?;
    if cost == 0 || remaining_damage < cost {
        return Err(ApplyError::InternalError(format!(
            "AssignPvpDamageToUnit: insufficient damage ({remaining_damage} < cost {cost})"
        )));
    }

    state
        .pvp_combat
        .as_deref_mut()
        .expect("validated above")
        .pending_attack
        .as_mut()
        .expect("validated above")
        .remaining_damage -= cost;

    let fortitude_negated =
        crate::action_pipeline::try_negate_wound_with_fortitude(state, blocker_idx, unit_instance_id);
    let wounds = if fortitude_negated {
        state.players[blocker_idx].units[unit_idx].used_resistance_this_combat = true;
        0
    } else {
        state.players[blocker_idx].units[unit_idx].wounded = true;
        1
    };

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::PvpDamageAssigned {
            attacker_id,
            blocker_id,
            damage: cost,
            target_unit_id: Some(unit_id),
            wounds,
            fortitude_negated,
            knocked_out: false,
        }],
    })
}

/// Apply `LegalAction::StealPvpArtifact`.
pub fn apply_steal_pvp_artifact(
    state: &mut GameState,
    player_idx: usize,
    card_id: &CardId,
    location: PvpArtifactLocation,
    unit_instance_id: Option<&UnitInstanceId>,
) -> Result<ApplyResult, ApplyError> {
    let (attacker_id, blocker_idx, blocker_id) = {
        let pvp = state.pvp_combat.as_deref().ok_or_else(|| {
            ApplyError::InternalError("StealPvpArtifact: no active PvP combat".into())
        })?;
        if pvp.phase != PvpCombatPhase::Melee || pvp.sub_phase != PvpSubPhase::AssignDamage {
            return Err(ApplyError::InternalError(
                "StealPvpArtifact: only legal during PvP Melee AssignDamage".into(),
            ));
        }
        let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
        if player_idx != attacker_idx {
            return Err(ApplyError::InternalError(
                "StealPvpArtifact: not the current PvP attacker".into(),
            ));
        }
        let pending = pvp.pending_attack.as_ref().ok_or_else(|| {
            ApplyError::InternalError("StealPvpArtifact: no pending PvP attack".into())
        })?;
        if pending.remaining_damage < PVP_ARTIFACT_STEAL_COST {
            return Err(ApplyError::InternalError(format!(
                "StealPvpArtifact: insufficient damage ({} < {PVP_ARTIFACT_STEAL_COST})",
                pending.remaining_damage
            )));
        }
        if pvp_active_taunt_redirect_unit(state, pvp, blocker_idx).is_some() {
            return Err(ApplyError::InternalError(
                "StealPvpArtifact: damage must be assigned to Taunt unit first".into(),
            ));
        }
        (
            state.players[attacker_idx].id.clone(),
            blocker_idx,
            state.players[blocker_idx].id.clone(),
        )
    };

    if !is_stealable_artifact_card(card_id) {
        return Err(ApplyError::InternalError(format!(
            "StealPvpArtifact: {} is not an Artifact card",
            card_id.as_str()
        )));
    }

    let is_mysterious_box = card_id.as_str() == CARD_MYSTERIOUS_BOX;
    let mut clear_mysterious_box = false;

    match location {
        PvpArtifactLocation::Discard => {
            if unit_instance_id.is_some() {
                return Err(ApplyError::InternalError(
                    "StealPvpArtifact: unit_instance_id must be None for Discard".into(),
                ));
            }
            let blocker = &mut state.players[blocker_idx];
            let pos = blocker
                .discard
                .iter()
                .position(|c| c == card_id)
                .ok_or_else(|| {
                    ApplyError::InternalError(format!(
                        "StealPvpArtifact: {} not found in blocker discard",
                        card_id.as_str()
                    ))
                })?;
            blocker.discard.remove(pos);
        }
        PvpArtifactLocation::PlayArea => {
            if unit_instance_id.is_some() {
                return Err(ApplyError::InternalError(
                    "StealPvpArtifact: unit_instance_id must be None for PlayArea".into(),
                ));
            }
            let blocker = &mut state.players[blocker_idx];
            if is_mysterious_box && !mysterious_box_in_play_area_is_stealable(blocker) {
                return Err(ApplyError::InternalError(
                    "StealPvpArtifact: Mysterious Box in this usage mode cannot be stolen from PlayArea"
                        .into(),
                ));
            }
            let pos = blocker
                .play_area
                .iter()
                .position(|c| c == card_id)
                .ok_or_else(|| {
                    ApplyError::InternalError(format!(
                        "StealPvpArtifact: {} not found in blocker play area",
                        card_id.as_str()
                    ))
                })?;
            blocker.play_area.remove(pos);
            clear_mysterious_box = is_mysterious_box;
        }
        PvpArtifactLocation::WoundedUnit => {
            let uid = unit_instance_id.ok_or_else(|| {
                ApplyError::InternalError(
                    "StealPvpArtifact: unit_instance_id required for WoundedUnit".into(),
                )
            })?;
            let blocker = &mut state.players[blocker_idx];
            let unit_wounded = blocker
                .units
                .iter()
                .any(|u| u.instance_id == *uid && u.wounded);
            if !unit_wounded {
                return Err(ApplyError::InternalError(
                    "StealPvpArtifact: target unit does not exist or is not wounded".into(),
                ));
            }
            let banner_pos = blocker
                .attached_banners
                .iter()
                .position(|b| b.unit_instance_id == *uid && b.banner_id == *card_id)
                .ok_or_else(|| {
                    ApplyError::InternalError(format!(
                        "StealPvpArtifact: {} not attached to wounded unit {}",
                        card_id.as_str(),
                        uid.as_str()
                    ))
                })?;
            blocker.attached_banners.remove(banner_pos);
            if is_mysterious_box {
                if let Some(pos) = blocker
                    .play_area
                    .iter()
                    .position(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
                {
                    blocker.play_area.remove(pos);
                }
                clear_mysterious_box = true;
            }
        }
    }

    if clear_mysterious_box {
        return_mysterious_box_revealed_artifact(state, blocker_idx);
    }

    state.players[player_idx].discard.push(card_id.clone());
    state
        .pvp_combat
        .as_deref_mut()
        .expect("validated above")
        .pending_attack
        .as_mut()
        .expect("validated above")
        .remaining_damage -= PVP_ARTIFACT_STEAL_COST;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::PvpArtifactStolen {
            attacker_id,
            blocker_id,
            card_id: card_id.clone(),
            location,
        }],
    })
}

/// Apply `LegalAction::ForcePvpRetreat`.
pub fn apply_force_pvp_retreat(
    state: &mut GameState,
    player_idx: usize,
    destination: HexCoord,
    cost: u32,
) -> Result<ApplyResult, ApplyError> {
    let (attacker_id, blocker_idx, blocker_id, combat_hex, aggressor_idx, remaining_damage) = {
        let pvp = state.pvp_combat.as_deref().ok_or_else(|| {
            ApplyError::InternalError("ForcePvpRetreat: no active PvP combat".into())
        })?;
        if pvp.phase != PvpCombatPhase::Melee || pvp.sub_phase != PvpSubPhase::AssignDamage {
            return Err(ApplyError::InternalError(
                "ForcePvpRetreat: only legal during PvP Melee AssignDamage".into(),
            ));
        }
        let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
        if player_idx != attacker_idx {
            return Err(ApplyError::InternalError(
                "ForcePvpRetreat: not the current PvP attacker".into(),
            ));
        }
        let pending = pvp.pending_attack.as_ref().ok_or_else(|| {
            ApplyError::InternalError("ForcePvpRetreat: no pending PvP attack".into())
        })?;
        if pvp_active_taunt_redirect_unit(state, pvp, blocker_idx).is_some() {
            return Err(ApplyError::InternalError(
                "ForcePvpRetreat: damage must be assigned to Taunt unit first".into(),
            ));
        }
        (
            state.players[attacker_idx].id.clone(),
            blocker_idx,
            state.players[blocker_idx].id.clone(),
            pvp.combat_hex_coord,
            pvp.aggressor_idx,
            pending.remaining_damage,
        )
    };

    let actual_cost = validate_retreat_destination(state, blocker_idx, combat_hex, destination)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "ForcePvpRetreat: ({}, {}) is not a valid retreat destination",
                destination.q, destination.r
            ))
        })?;
    if actual_cost != cost {
        return Err(ApplyError::InternalError(format!(
            "ForcePvpRetreat: cost mismatch (got {cost}, expected {actual_cost})"
        )));
    }
    if remaining_damage < actual_cost {
        return Err(ApplyError::InternalError(format!(
            "ForcePvpRetreat: insufficient damage ({remaining_damage} < {actual_cost})"
        )));
    }

    state
        .pvp_combat
        .as_deref_mut()
        .expect("validated above")
        .pending_attack
        .as_mut()
        .expect("validated above")
        .remaining_damage -= actual_cost;

    let blocker = &mut state.players[blocker_idx];
    blocker.position = Some(destination);
    if blocker_idx == aggressor_idx {
        movement::record_move_step(blocker, combat_hex, destination);
    }

    let mut events = vec![
        GameEvent::PlayerMoved {
            player_id: blocker_id.clone(),
            from: combat_hex,
            to: destination,
        },
        GameEvent::PvpForcedRetreat {
            attacker_id,
            blocker_id,
            destination,
            damage_spent: actual_cost,
        },
    ];
    events.extend(end_pvp_by_forced_retreat(state, player_idx, blocker_idx));

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events,
    })
}

/// Commit accumulated eligible attacks during PvP `Attack` (`Attack -> Block`).
pub fn apply_pvp_resolve_attack(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let (phase, attacker_idx, blocker_idx, attacker_id, blocker_id) = {
        let pvp = state
            .pvp_combat
            .as_deref()
            .ok_or_else(|| ApplyError::InternalError("ResolveAttack: no active PvP combat".into()))?;
        if pvp.phase == PvpCombatPhase::DefenderAttendance {
            return Err(ApplyError::InternalError(
                "ResolveAttack: cannot attack during DefenderAttendance".into(),
            ));
        }
        if pvp.sub_phase != PvpSubPhase::Attack {
            return Err(ApplyError::InternalError(
                "ResolveAttack: not in PvP Attack sub-phase".into(),
            ));
        }
        let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
        if player_idx != attacker_idx {
            return Err(ApplyError::InternalError(
                "ResolveAttack: not the current PvP attacker".into(),
            ));
        }
        (
            pvp.phase,
            attacker_idx,
            blocker_idx,
            state.players[attacker_idx].id.clone(),
            state.players[blocker_idx].id.clone(),
        )
    };

    let attack_elements = {
        let pvp = state.pvp_combat.as_deref().expect("validated above");
        pvp_eligible_attack_elements(state, pvp, attacker_idx)
    };
    let total_attack = attack_elements.total();
    if total_attack == 0 {
        return Err(ApplyError::InternalError(
            "ResolveAttack: no eligible PvP attack accumulated".into(),
        ));
    }

    let attacker_acc = &mut state.players[attacker_idx].combat_accumulator;
    attacker_acc.attack = Default::default();
    attacker_acc.assigned_attack = Default::default();
    crate::combat::clear_attack_defeat_trackers(&mut state.players[attacker_idx]);

    let (unit_ids, pools, mana_spent) = {
        let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
        (
            std::mem::take(&mut pvp.current_attack_unit_ids),
            std::mem::take(&mut pvp.current_attack_unit_pools),
            std::mem::take(&mut pvp.current_attack_mana_spent),
        )
    };
    let (contributions, hero_contributed) = {
        let pvp = state.pvp_combat.as_deref().expect("validated above");
        let mut contributions = Vec::new();
        let mut contributions_total = 0u32;
        for uid in &unit_ids {
            if let Some(pool) = pools.get(uid) {
                let unit_elems = eligible_attack_elements_from_pool(state, pvp, attacker_idx, pool);
                let unit_total = unit_elems.total();
                if unit_total > 0 {
                    contributions_total = contributions_total.saturating_add(unit_total);
                    contributions.push(PvpUnitContribution {
                        unit_instance_id: uid.clone(),
                        elements: unit_elems,
                        prevented: false,
                    });
                }
            }
        }
        let hero_contributed = total_attack > contributions_total;
        (contributions, hero_contributed)
    };
    let attacking_unit_ids = unit_ids;

    let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
    pvp.consecutive_passes = 0;
    pvp.swiftness_removed = false;
    pvp.last_block_reduced_to_zero_by = None;
    pvp.current_block_unit_ids.clear();
    pvp.pending_attack = Some(PvpPendingAttack {
        elements: attack_elements,
        total_attack,
        remaining_damage: total_attack,
        block_applied: 0,
        is_melee: phase == PvpCombatPhase::Melee,
        attacking_unit_ids,
        contributions,
        hero_contributed,
        taunt_redirect_unit_id: None,
        mana_spent,
    });
    pvp.sub_phase = PvpSubPhase::Block;
    let _ = blocker_idx;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![
            GameEvent::PvpAttackDeclared {
                attacker_id,
                blocker_id: blocker_id.clone(),
                phase,
                total_attack,
                attack_elements,
            },
            GameEvent::PvpPhaseChanged {
                phase,
                sub_phase: PvpSubPhase::Block,
                active_player_id: blocker_id,
            },
        ],
    })
}

/// Pass in PvP `Attack` or finish blocking in PvP `Block`.
pub fn apply_pvp_end_combat_phase(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let (phase, sub_phase, attacker_idx, blocker_idx, attacker_id, blocker_id) = {
        let pvp = state.pvp_combat.as_deref().ok_or_else(|| {
            ApplyError::InternalError("EndCombatPhase: no active PvP combat".into())
        })?;
        if pvp.phase == PvpCombatPhase::DefenderAttendance {
            return Err(ApplyError::InternalError(
                "EndCombatPhase: cannot end phase during DefenderAttendance".into(),
            ));
        }
        let (attacker_idx, blocker_idx) = pvp_attacker_and_blocker_idx(pvp);
        (
            pvp.phase,
            pvp.sub_phase,
            attacker_idx,
            blocker_idx,
            state.players[attacker_idx].id.clone(),
            state.players[blocker_idx].id.clone(),
        )
    };

    match sub_phase {
        PvpSubPhase::Attack => {
            if player_idx != attacker_idx {
                return Err(ApplyError::InternalError(
                    "EndCombatPhase: not the current PvP attacker".into(),
                ));
            }
            let attacker_acc = &mut state.players[attacker_idx].combat_accumulator;
            attacker_acc.attack = Default::default();
            attacker_acc.assigned_attack = Default::default();
            crate::combat::clear_attack_defeat_trackers(&mut state.players[attacker_idx]);

            let consecutive_passes = {
                let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
                pvp.current_attack_unit_ids.clear();
                pvp.current_attack_unit_pools.clear();
                pvp.current_attack_mana_spent = 0;
                pvp.last_block_reduced_to_zero_by = None;
                pvp.consecutive_passes = pvp.consecutive_passes.saturating_add(1);
                pvp.consecutive_passes
            };

            let mut events = vec![GameEvent::PvpAttackPassed {
                player_id: attacker_id,
                phase,
                consecutive_passes,
            }];

            if consecutive_passes >= 2 {
                match phase {
                    PvpCombatPhase::RangedSiege => events.extend(begin_pvp_melee(state)),
                    PvpCombatPhase::Melee => events.extend(finish_pvp_combat_draw(state)),
                    PvpCombatPhase::DefenderAttendance => unreachable!("checked above"),
                }
            } else {
                let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
                pvp.current_attacker_id = Some(blocker_id.clone());
                if phase == PvpCombatPhase::Melee {
                    grant_pending_melee_attack_bonuses(state, blocker_idx);
                }
                events.push(GameEvent::PvpPhaseChanged {
                    phase,
                    sub_phase: PvpSubPhase::Attack,
                    active_player_id: blocker_id,
                });
            }

            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events,
            })
        }
        PvpSubPhase::Block => {
            if player_idx != blocker_idx {
                return Err(ApplyError::InternalError(
                    "EndCombatPhase: not the current PvP blocker".into(),
                ));
            }
            let (attack_elements, attack_total, swiftness_removed, unprevented_ids, hero_contributed) = {
                let pvp = state.pvp_combat.as_deref().expect("validated above");
                let pending = pvp.pending_attack.as_ref().ok_or_else(|| {
                    ApplyError::InternalError("EndCombatPhase: no pending PvP attack to block".into())
                })?;
                let unprevented_ids: Vec<UnitInstanceId> = pending
                    .contributions
                    .iter()
                    .filter(|c| !c.prevented)
                    .map(|c| c.unit_instance_id.clone())
                    .collect();
                (
                    pending.elements,
                    pending.total_attack,
                    pvp.swiftness_removed,
                    unprevented_ids,
                    pending.hero_contributed,
                )
            };

            let is_swift_like = phase == PvpCombatPhase::RangedSiege && !swiftness_removed;
            let eval = {
                let blocker_acc = &state.players[blocker_idx].combat_accumulator;
                evaluate_pvp_block(
                    &attack_elements,
                    &blocker_acc.block_elements,
                    &blocker_acc.swift_block_elements,
                    is_swift_like,
                )
            };

            let blocker_acc = &mut state.players[blocker_idx].combat_accumulator;
            blocker_acc.block = 0;
            blocker_acc.block_elements = ElementalValues::default();
            blocker_acc.swift_block_elements = ElementalValues::default();
            blocker_acc.assigned_block = 0;
            blocker_acc.assigned_block_elements = ElementalValues::default();

            let mut events = vec![GameEvent::PvpBlockResolved {
                blocker_id: blocker_id.clone(),
                attacker_id: attacker_id.clone(),
                phase,
                effective_block: eval.effective_block,
                damage_reduction: eval.damage_reduction,
                remaining_damage: eval.remaining_damage,
                swiftness_removed,
            }];

            if let Some(pvp) = state.pvp_combat.as_deref_mut() {
                pvp.current_block_unit_ids.clear();
                pvp.current_attack_mana_spent = 0;
            }

            if attack_total > 0 && eval.remaining_damage == 0 {
                let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
                pvp.last_block_reduced_to_zero_by = Some(blocker_id.clone());
                let blocked_list = pvp
                    .blocked_units_by_player
                    .entry(blocker_id.clone())
                    .or_default();
                for uid in &unprevented_ids {
                    if !blocked_list.contains(uid) {
                        blocked_list.push(uid.clone());
                    }
                }
                let count_inc = u32::from(hero_contributed || unprevented_ids.is_empty())
                    + unprevented_ids.len() as u32;
                *pvp.blocked_enemy_counts_by_player
                    .entry(blocker_id.clone())
                    .or_insert(0) += count_inc;

                pvp.pending_attack = None;
                pvp.swiftness_removed = false;
                pvp.current_attack_unit_ids.clear();
                pvp.current_attack_unit_pools.clear();
                pvp.sub_phase = PvpSubPhase::Attack;
                pvp.current_attacker_id = Some(blocker_id.clone());
                if phase == PvpCombatPhase::Melee {
                    grant_pending_melee_attack_bonuses(state, blocker_idx);
                }
                let excess = eval.damage_reduction.saturating_sub(attack_total);
                resolve_pvp_block_specials(
                    state,
                    blocker_idx,
                    attacker_idx,
                    phase,
                    &unprevented_ids,
                    excess,
                );
                events.push(GameEvent::PvpPhaseChanged {
                    phase,
                    sub_phase: PvpSubPhase::Attack,
                    active_player_id: blocker_id,
                });
            } else if attack_total == 0 {
                remove_untriggered_burning_shields(state, &blocker_id);
                let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
                pvp.last_block_reduced_to_zero_by = None;
                pvp.pending_attack = None;
                pvp.swiftness_removed = false;
                pvp.current_attack_unit_ids.clear();
                pvp.current_attack_unit_pools.clear();
                pvp.sub_phase = PvpSubPhase::Attack;
                pvp.current_attacker_id = Some(blocker_id.clone());
                if phase == PvpCombatPhase::Melee {
                    grant_pending_melee_attack_bonuses(state, blocker_idx);
                }
                events.push(GameEvent::PvpPhaseChanged {
                    phase,
                    sub_phase: PvpSubPhase::Attack,
                    active_player_id: blocker_id,
                });
            } else {
                remove_untriggered_burning_shields(state, &blocker_id);
                let mut remaining = eval.remaining_damage;
                if apply_pvp_hero_damage_reduction(
                    state,
                    blocker_idx,
                    &attack_elements,
                    &mut remaining,
                ) {
                    let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
                    pvp.last_block_reduced_to_zero_by = None;
                    pvp.pending_attack = None;
                    pvp.swiftness_removed = false;
                    pvp.current_attack_unit_ids.clear();
                    pvp.current_attack_unit_pools.clear();
                    pvp.sub_phase = PvpSubPhase::Attack;
                    pvp.current_attacker_id = Some(blocker_id.clone());
                    if phase == PvpCombatPhase::Melee {
                        grant_pending_melee_attack_bonuses(state, blocker_idx);
                    }
                    events.push(GameEvent::PvpPhaseChanged {
                        phase,
                        sub_phase: PvpSubPhase::Attack,
                        active_player_id: blocker_id,
                    });
                } else {
                    let pvp = state.pvp_combat.as_deref_mut().expect("validated above");
                    pvp.last_block_reduced_to_zero_by = None;
                    if let Some(ref mut pending) = pvp.pending_attack {
                        pending.block_applied = eval.damage_reduction;
                        pending.remaining_damage = remaining;
                    }
                    pvp.sub_phase = PvpSubPhase::AssignDamage;
                    events.push(GameEvent::PvpPhaseChanged {
                        phase,
                        sub_phase: PvpSubPhase::AssignDamage,
                        active_player_id: attacker_id,
                    });
                }
            }

            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events,
            })
        }
        PvpSubPhase::AssignDamage => {
            if player_idx != attacker_idx {
                return Err(ApplyError::InternalError(
                    "EndCombatPhase: not the current PvP attacker".into(),
                ));
            }
            let has_taunt = state
                .pvp_combat
                .as_deref()
                .is_some_and(|pvp| pvp_active_taunt_redirect_unit(state, pvp, blocker_idx).is_some());
            if has_taunt {
                return Err(ApplyError::InternalError(
                    "EndCombatPhase: damage must be assigned to Taunt unit first".into(),
                ));
            }
            let events = advance_after_pvp_damage_assignment(state);
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events,
            })
        }
    }
}

// =============================================================================
// Resource-Gating Predicates (consumed by mana, skills, and PR 2–4)
// =============================================================================

/// Whether `player_idx` is currently fighting PvP combat as a Partial-attending defender.
pub fn is_pvp_partial_defender(state: &GameState, player_idx: usize) -> bool {
    state.pvp_combat.as_ref().is_some_and(|pvp| {
        pvp.phase != PvpCombatPhase::DefenderAttendance
            && pvp.defender_idx == player_idx
            && pvp.defender_attendance == Some(PvpDefenderAttendance::Partial)
    })
}

/// Whether PvP rules permit `player_idx` to activate `def` right now.
pub fn can_player_activate_skill(
    state: &GameState,
    player_idx: usize,
    def: &mk_data::skills::SkillDefinition,
) -> bool {
    let Some(ref pvp) = state.pvp_combat else {
        return true;
    };
    match pvp.phase {
        PvpCombatPhase::DefenderAttendance => {
            player_idx == pvp.defender_idx && def.is_motivation
        }
        PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee => {
            // Motivation has SkillPhaseRestriction::NoCombat and is only valid during DefenderAttendance.
            let is_partial_defender = player_idx == pvp.defender_idx
                && pvp.defender_attendance == Some(PvpDefenderAttendance::Partial);
            !def.is_motivation
                && !is_partial_defender
                && (player_idx == pvp.aggressor_idx || player_idx == pvp.defender_idx)
        }
    }
}

/// Whether `player_idx` may use melee unit attack abilities during PvP `RangedSiege`
/// because `AddSiegeToAttacks` routes them into the Siege pool.
pub fn pvp_ranged_siege_allows_melee_unit_attack(
    state: &GameState,
    player_idx: usize,
) -> bool {
    state.pvp_combat.as_deref().is_some_and(|pvp| {
        pvp.phase == PvpCombatPhase::RangedSiege
            && pvp.sub_phase == PvpSubPhase::Attack
            && crate::combat::has_add_siege_to_attacks(state, player_idx)
    })
}

/// Map the current PvP combat phase/sub-phase onto the equivalent PvE `CombatPhase`.
pub fn pvp_phase_as_combat_phase(pvp: &PvpCombatState) -> Option<CombatPhase> {
    match (pvp.phase, pvp.sub_phase) {
        (PvpCombatPhase::DefenderAttendance, _) => None,
        (PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee, PvpSubPhase::Block) => {
            Some(CombatPhase::Block)
        }
        (PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee, PvpSubPhase::AssignDamage) => {
            Some(CombatPhase::AssignDamage)
        }
        (PvpCombatPhase::RangedSiege, PvpSubPhase::Attack) => Some(CombatPhase::RangedSiege),
        (PvpCombatPhase::Melee, PvpSubPhase::Attack) => Some(CombatPhase::Attack),
    }
}

// =============================================================================
// Post-Combat Lifecycle Completion
// =============================================================================

/// Complete PvP combat and run Full or Partial Attendance post-combat lifecycle.
///
/// Called by Forced Retreat (`#457`) and Draw Withdrawal (`#458`).
pub fn finish_pvp_combat(state: &mut GameState) {
    // Capture Partial defender's normal Source allowance BEFORE removing `state.pvp_combat`,
    // otherwise `is_pvp_partial_defender` becomes false and base allowance jumps from 0 to 1.
    let partial_base_allowance = state
        .pvp_combat
        .as_ref()
        .map(|pvp| mana::normal_source_dice_allowance(state, pvp.defender_idx) as u32)
        .unwrap_or(0);

    let Some(pvp) = state.pvp_combat.take() else {
        return;
    };

    modifiers::expire_modifiers_combat(&mut state.active_modifiers);
    clear_pvp_participant_accumulators(state, pvp.aggressor_idx, pvp.defender_idx);
    for participant_idx in [pvp.aggressor_idx, pvp.defender_idx] {
        if let Some(participant) = state.players.get_mut(participant_idx) {
            for unit in &mut participant.units {
                unit.used_resistance_this_combat = false;
            }
            participant.skill_cooldowns.used_this_combat.clear();
        }
    }
    if let Some(agg) = state.players.get_mut(pvp.aggressor_idx) {
        agg.flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    }

    match pvp.defender_attendance {
        Some(PvpDefenderAttendance::Full) => {
            // Reuse CooperativeAssaultEndTurn to sequence Aggressor -> Defender post-combat
            // healing/EndTurn while deferring End-of-Round checks across both participants.
            state.pending_cooperative_assault_end_turn = Some(CooperativeAssaultEndTurn {
                proposer_idx: pvp.aggressor_idx,
                participant_order: vec![pvp.aggressor_id, pvp.defender_id],
                completed_participants: Vec::new(),
                proposer_time_bending: false,
                volkare_defense_outcome: None,
            });
        }
        Some(PvpDefenderAttendance::Partial) | None => {
            cleanup_partial_defender_on_combat_end(state, pvp.defender_idx, partial_base_allowance);
        }
    }
}

fn cleanup_partial_defender_on_combat_end(
    state: &mut GameState,
    defender_idx: usize,
    base_allowance: u32,
) {
    let defender_id = state.players[defender_idx].id.clone();

    // 1. Settle any Source Opening returns for the Partial defender without pausing on reroll
    //    (used dice are rerolled by `return_player_dice` immediately afterward).
    while let Some(idx) = state
        .pending_source_opening_returns
        .iter()
        .rposition(|r| r.returning_player_id == defender_id)
    {
        let returned = state.pending_source_opening_returns.remove(idx);
        let required_baseline = returned.used_die_count_at_return.max(base_allowance);
        let extra_dice_used = (state.players[defender_idx].used_die_ids.len() as u32)
            .saturating_sub(required_baseline);
        if extra_dice_used > 0 {
            // Partial PvP cleanup has no end-turn stage, so auto-settle the most recently
            // spent eligible basic die without pausing for die-choice or reroll prompts.
            if let Some((extra_die_id, basic)) = state.players[defender_idx]
                .used_die_ids
                .iter()
                .rev()
                .find_map(|die_id| {
                    mana::source_opening_die_basic_color(state, defender_idx, die_id)
                        .map(|color| (die_id.clone(), color))
                })
            {
                if let Some(owner_idx) =
                    state.players.iter().position(|p| p.id == returned.owner_id)
                {
                    crate::effect_queue::gain_crystal_color(state, owner_idx, basic);
                }
                // Consume/reroll the matched die so a second Source Opening return
                // cannot double-credit the same extra die.
                mana::return_source_opening_die(state, defender_idx, &extra_die_id, true);
            }
        }
    }

    // 2. Return used Source dice and expire Turn-duration modifiers.
    mana::return_player_dice(state, defender_idx);
    modifiers::expire_modifiers_turn_end(&mut state.active_modifiers, &defender_id);

    // 3. Clean up Mysterious Box if borrowed during Partial combat.
    end_turn::apply_mysterious_box_cleanup(state, defender_idx);

    // 3b. Flush any Blitz line-crossing bonus Fame without advancing level/stats/skills.
    end_turn::flush_blitz_level_bonus(state, defender_idx);

    // 4-6. Discard play area (no draw/level-up), reset turn mana (preserving crystals and
    //      stored Mana Steal die), and clear transient combat/turn flags while preserving
    //      round/pre-attendance flags and cooldowns.
    let defender = &mut state.players[defender_idx];
    defender.discard.append(&mut defender.play_area);
    end_turn::reset_player_turn_mana(defender);

    defender.move_points = 0;
    defender.influence_points = 0;
    defender.healing_points = 0;
    defender.cards_played_this_turn = 0;
    defender.spent_crystals_this_turn = Crystals::default();
    defender.spell_colors_cast_this_turn.clear();
    defender.spells_cast_by_color_this_turn.clear();
    defender.units_attacked_or_blocked_this_turn.clear();
    defender.wounds_received_this_turn = WoundsReceived::default();
    defender.scheduled_card_effects.clear();

    defender.flags.remove(
        PlayerFlags::USED_MANA_FROM_SOURCE
            | PlayerFlags::KNOCKED_OUT
            | PlayerFlags::WOUND_IMMUNITY_ACTIVE
            | PlayerFlags::BANNER_OF_PROTECTION_ACTIVE
            | PlayerFlags::CRYSTAL_MASTERY_POWERED_ACTIVE
            | PlayerFlags::IS_INTERACTING
            | PlayerFlags::IS_PEACEFUL_MOMENT_HEALING
            | PlayerFlags::PEACEFUL_MOMENT_ALLOW_REFRESH
            | PlayerFlags::HAS_MOVED_THIS_TURN
            | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::HAS_COMBATTED_THIS_TURN
            | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
            | PlayerFlags::DISCARDED_CARD_THIS_TURN,
    );

    // 7. Restore stashed Rethink / ManaSteal / Preparation pending for the defender's regular turn.
    defender.pending.restore_stashed_turn_start_pending();
}
