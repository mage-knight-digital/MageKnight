//! Player vs. Player (PvP) combat initiation, conditions, and Defender Attendance (`#452`, `#453`).
//!
//! Subsequent milestones extend this module with Ranged/Siege (`#454`), Melee (`#455`),
//! Damage Assignment (`#456`), Artifact Stealing & Forced Retreat (`#457`),
//! Outcome & Fame (`#458`), and Special Combat Effects (`#459`).

use mk_data::cards::CARD_WOUND;
use mk_data::tactics::TACTIC_SPARING_POWER;
use mk_types::enums::{
    CombatPhase, PvpBlockReason, PvpCombatPhase, PvpDefenderAttendance, PvpSubPhase, SiteType,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::PlayerId;
use mk_types::pending::{ActivePending, PendingTacticDecision};
use mk_types::state::{
    CombatAccumulator, CooperativeAssaultEndTurn, Crystals, GameState, PlayerFlags, PlayerState,
    PvpCombatState, WoundsReceived,
};

use crate::action_result::{ApplyError, ApplyResult};
use crate::end_turn;
use crate::mana;
use crate::modifiers;
use crate::movement;

// =============================================================================
// Hex Exemption & Player Presence Queries
// =============================================================================

/// Whether `site_type` is unconditionally exempt from PvP (normal Portal or City).
///
/// Prefer [`is_pvp_exempt_hex`] when a `GameState` is available so closed Portals
/// (*One to Return*) and destroyed Cities (*The Lost Relic*) are handled accurately.
pub fn is_pvp_exempt_site(site_type: SiteType) -> bool {
    matches!(site_type, SiteType::Portal | SiteType::City)
}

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

fn maybe_offer_defender_sparing_power(state: &mut GameState) {
    let Some(defender_idx) = state.pvp_combat.as_ref().map(|p| p.defender_idx) else {
        return;
    };
    let offer_sparing_power = {
        let defender = &state.players[defender_idx];
        !defender.pending.has_active()
            && defender.selected_tactic.as_ref().map(|t| t.as_str()) == Some(TACTIC_SPARING_POWER)
            && !defender.flags.contains(PlayerFlags::TACTIC_FLIPPED)
            && !defender
                .flags
                .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN)
    };
    if offer_sparing_power {
        let defender = &mut state.players[defender_idx];
        defender.flags.insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
        defender.pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::SparingPower,
        ));
    }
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
    maybe_offer_defender_sparing_power(state);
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
            maybe_offer_defender_sparing_power(state);
        }
        Some(PvpDefenderAttendance::Full) => begin_pvp_ranged_siege(state),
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

            if !state.players[defender_idx].pending.has_active() {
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
            if player_idx == pvp.defender_idx
                && pvp.defender_attendance == Some(PvpDefenderAttendance::Partial)
            {
                // Motivation has SkillPhaseRestriction::NoCombat so phase checks block it once combat begins.
                def.is_motivation
            } else {
                player_idx == pvp.aggressor_idx || player_idx == pvp.defender_idx
            }
        }
    }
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

    if let Some(agg) = state.players.get_mut(pvp.aggressor_idx) {
        agg.combat_accumulator = CombatAccumulator::default();
        agg.flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    }
    if let Some(def) = state.players.get_mut(pvp.defender_idx) {
        def.combat_accumulator = CombatAccumulator::default();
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
            if let Some((extra_die_id, basic)) = state.players[defender_idx]
                .used_die_ids
                .iter()
                .rev()
                .find_map(|die_id| {
                    let die = state.source.dice.iter().find(|d| d.id == *die_id)?;
                    let basic = crate::card_play::to_basic_mana_color(die.color)?;
                    Some((die_id.clone(), basic))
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

    // 4-6. Discard play area (no draw/level-up), reset turn mana (preserving crystals and
    //      stored Mana Steal die), and clear transient combat/turn flags while preserving
    //      round/pre-attendance flags and cooldowns.
    let defender = &mut state.players[defender_idx];
    defender.discard.append(&mut defender.play_area);
    end_turn::reset_player_turn_mana(defender);

    defender.move_points = 0;
    defender.influence_points = 0;
    defender.healing_points = 0;
    defender.combat_accumulator = CombatAccumulator::default();
    defender.spent_crystals_this_turn = Crystals::default();
    defender.spell_colors_cast_this_turn.clear();
    defender.spells_cast_by_color_this_turn.clear();
    defender.units_attacked_or_blocked_this_turn.clear();
    defender.wounds_received_this_turn = WoundsReceived::default();
    defender.skill_cooldowns.used_this_combat.clear();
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
