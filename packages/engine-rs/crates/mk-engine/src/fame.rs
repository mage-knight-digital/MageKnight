//! Fame awards and Magical Seals competitive catch-up variant (`#503`).

use mk_data::levels::LEVEL_THRESHOLDS;
use mk_types::enums::{
    CombatContext, CombatPhase, GamePhase, MagicalSealsVariant, ManaColor, RoundPhase,
    ALL_MANA_COLORS,
};
use mk_types::events::GameEvent;
use mk_types::legal_action::LegalAction;
use mk_types::rng::RngState;
use mk_types::state::{GameState, MagicalSeal, PlayerFlags};

use crate::action_pipeline::{ApplyError, ApplyResult};
use crate::mana;

const MILD_SEAL_ROWS: [u32; 4] = [3, 5, 7, 9];
const HEAVY_SEAL_ROWS: [u32; 8] = [3, 4, 5, 6, 7, 8, 9, 10];
const HEAVY_GOLD_SEAL_ROW: u32 = 2;

/// Initialize Magical Seal tokens for the selected variant using `rng`.
///
/// Returns an empty list (and does not consume `rng`) when `variant` is `None`.
/// Invariant: returned vector is strictly ascending by `row`.
pub fn init_magical_seals(
    variant: Option<MagicalSealsVariant>,
    rng: &mut RngState,
) -> Vec<MagicalSeal> {
    match variant {
        None => Vec::new(),
        Some(MagicalSealsVariant::Mild) => {
            let mut colors = [
                ManaColor::Red,
                ManaColor::Blue,
                ManaColor::Green,
                ManaColor::White,
            ];
            rng.shuffle(&mut colors);
            MILD_SEAL_ROWS
                .into_iter()
                .zip(colors)
                .map(|(row, color)| MagicalSeal {
                    row,
                    threshold: LEVEL_THRESHOLDS[(row - 1) as usize],
                    color,
                })
                .collect()
        }
        Some(MagicalSealsVariant::Heavy) => {
            let mut colors = [
                ManaColor::Red,
                ManaColor::Red,
                ManaColor::Blue,
                ManaColor::Blue,
                ManaColor::Green,
                ManaColor::Green,
                ManaColor::White,
                ManaColor::White,
            ];
            rng.shuffle(&mut colors);
            let mut seals = Vec::with_capacity(HEAVY_SEAL_ROWS.len() + 1);
            seals.push(MagicalSeal {
                row: HEAVY_GOLD_SEAL_ROW,
                threshold: LEVEL_THRESHOLDS[(HEAVY_GOLD_SEAL_ROW - 1) as usize],
                color: ManaColor::Gold,
            });
            seals.extend(
                HEAVY_SEAL_ROWS
                    .into_iter()
                    .zip(colors)
                    .map(|(row, color)| MagicalSeal {
                        row,
                        threshold: LEVEL_THRESHOLDS[(row - 1) as usize],
                        color,
                    }),
            );
            seals
        }
    }
}

/// Lowest remaining Magical Seal blocking entry to its Fame row, if any.
pub fn lowest_blocking_seal(state: &GameState) -> Option<&MagicalSeal> {
    state.magical_seals.first()
}

/// Maximum Fame reachable while `seals` remain on the Fame track.
pub fn fame_cap_for_seals(seals: &[MagicalSeal]) -> Option<u32> {
    seals.first().map(|seal| seal.threshold.saturating_sub(1))
}

/// Maximum Fame reachable under the current lowest Magical Seal, if any.
pub fn fame_cap(state: &GameState) -> Option<u32> {
    fame_cap_for_seals(&state.magical_seals)
}

/// Apply `amount` Fame directly to `player` under an optional `cap`, returning actual gain.
pub(crate) fn award_fame_to_player(
    player: &mut mk_types::state::PlayerState,
    amount: u32,
    cap: Option<u32>,
) -> u32 {
    if amount == 0 {
        return 0;
    }
    let old_fame = player.fame;
    let raw_new = old_fame.saturating_add_unsigned(amount);
    let new_fame = match cap {
        Some(cap) => raw_new.min(i32::try_from(cap).unwrap_or(i32::MAX).max(old_fame)),
        None => raw_new,
    };
    player.fame = new_fame;
    new_fame.abs_diff(old_fame)
}

/// Award `amount` Fame to `player_idx`, clamping at the lowest remaining Magical Seal.
///
/// Excess Fame above `threshold - 1` is permanently discarded (never banked or refunded).
/// Returns the actual Fame gained (`new_fame - old_fame`).
pub fn award_fame(state: &mut GameState, player_idx: usize, amount: u32) -> u32 {
    let cap = fame_cap(state);
    award_fame_to_player(&mut state.players[player_idx], amount, cap)
}

/// Split capped combat Fame between non-garrison and garrison enemies.
///
/// Allocates post-cap Fame to non-garrison/provoked enemies first so Keep
/// half-Fame reduction never steals Fame earned from provoked rampagers.
/// Shared by defeat settlement and `EnemyDefeated` event synthesis so both
/// paths stay aligned regardless of `combat.enemies` order.
pub(crate) fn split_capped_fame_non_garrison_first(
    total_base_fame: u32,
    garrison_base_fame: u32,
    actual_fame_gained: u32,
) -> (u32, u32) {
    let non_garrison_base = total_base_fame.saturating_sub(garrison_base_fame);
    let non_garrison_actual = actual_fame_gained.min(non_garrison_base);
    let garrison_actual = actual_fame_gained.saturating_sub(non_garrison_actual);
    (non_garrison_actual, garrison_actual)
}

/// Compute the incremental Fame award and updated cumulative raw garrison total
/// for a garrison defeat (or Interactive Combat `+1` bonus) in `combat_context`.
///
/// Under `OtherPlayerFortifiedSite`, awards `new_raw.div_ceil(2) - prev_raw.div_ceil(2)`
/// so multi-token garrisons defeated across separate attacks match a single combined
/// defeat without discarding non-garrison Fame against a Magical Seal cap.
pub(crate) fn garrison_fame_delta(
    combat_context: CombatContext,
    prev_raw: u32,
    garrison_raw_delta: u32,
) -> (u32, u32) {
    if combat_context == CombatContext::OtherPlayerFortifiedSite {
        let new_raw = prev_raw + garrison_raw_delta;
        let halved_delta = new_raw.div_ceil(2) - prev_raw.div_ceil(2);
        (halved_delta, new_raw)
    } else {
        (garrison_raw_delta, prev_raw)
    }
}

fn can_attempt_seal_removal(state: &GameState, player_idx: usize) -> bool {
    if state.phase != GamePhase::Round
        || state.game_ended
        || state.round_phase != RoundPhase::PlayerTurns
        || state.pvp_combat.is_some()
        || state.pending_cooperative_assault.is_some()
        || state.pending_volkare_coop.is_some()
        || crate::legal_actions::immediate_blocking_pending_player_idx(state).is_some()
        || !crate::legal_actions::is_active_player(state, player_idx)
        || crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx)
    {
        return false;
    }
    if state
        .combat
        .as_ref()
        .is_some_and(|c| c.phase == CombatPhase::AssignDamage)
    {
        return false;
    }
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    if player.flags.contains(PlayerFlags::IS_RESTING)
        || player
            .flags
            .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
        || player.pending.has_active()
    {
        return false;
    }
    if state.combat.is_none()
        && (crate::legal_actions::utils::must_forfeit_or_announce(state, player)
            || crate::legal_actions::utils::all_wounds_blocks_turn(state, player)
            || player.maze_entry.is_some())
    {
        return false;
    }
    true
}

/// Enumerate legal `RemoveMagicalSeal` actions for the lowest remaining seal.
pub fn enumerate_remove_magical_seal_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    if !can_attempt_seal_removal(state, player_idx) {
        return;
    }
    let Some(seal) = lowest_blocking_seal(state) else {
        return;
    };

    if seal.color == ManaColor::Gold {
        for color in ALL_MANA_COLORS {
            if mana::has_direct_mana_source(state, player_idx, color) {
                actions.push(LegalAction::RemoveMagicalSeal {
                    row: seal.row,
                    mana_color: color,
                });
            }
        }
    } else if mana::can_afford_mana_cost(state, player_idx, seal.color) {
        actions.push(LegalAction::RemoveMagicalSeal {
            row: seal.row,
            mana_color: seal.color,
        });
    }
}

/// Execute `LegalAction::RemoveMagicalSeal` (free action, discards seal token from game).
pub(crate) fn apply_remove_magical_seal(
    state: &mut GameState,
    player_idx: usize,
    row: u32,
    mana_color: ManaColor,
) -> Result<ApplyResult, ApplyError> {
    if !can_attempt_seal_removal(state, player_idx) {
        return Err(ApplyError::InternalError(
            "RemoveMagicalSeal: not allowed in current turn/combat state".into(),
        ));
    }

    let seal = *lowest_blocking_seal(state).ok_or_else(|| {
        ApplyError::InternalError("RemoveMagicalSeal: no magical seals remain".into())
    })?;
    if seal.row != row {
        return Err(ApplyError::InternalError(format!(
            "RemoveMagicalSeal: row {row} is not the lowest remaining seal (row {})",
            seal.row
        )));
    }

    let payment = if seal.color == ManaColor::Gold {
        mana::select_direct_mana_payment(state, player_idx, mana_color).ok_or_else(|| {
            ApplyError::InternalError(format!(
                "RemoveMagicalSeal: no direct {mana_color:?} mana source available for Gold seal"
            ))
        })?
    } else {
        if mana_color != seal.color {
            return Err(ApplyError::InternalError(format!(
                "RemoveMagicalSeal: seal on row {row} requires {:?}, got {mana_color:?}",
                seal.color
            )));
        }
        mana::select_mana_payment(state, player_idx, mana_color).ok_or_else(|| {
            ApplyError::InternalError(format!(
                "RemoveMagicalSeal: cannot afford {mana_color:?} mana for seal on row {row}"
            ))
        })?
    };

    let consumed_colors =
        mana::consume_mana_payment_plan_for_costs(state, player_idx, &[payment], &[mana_color])
            .map_err(|msg| ApplyError::InternalError(format!("RemoveMagicalSeal: {msg}")))?;
    for color in consumed_colors {
        crate::card_play::check_mana_enhancement_trigger(state, player_idx, color);
    }

    let removed = state.magical_seals.remove(0);
    debug_assert_eq!(removed.row, row);

    let player_id = state.players[player_idx].id.clone();
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::MagicalSealRemoved {
            player_id,
            row,
            mana_color,
        }],
    })
}
