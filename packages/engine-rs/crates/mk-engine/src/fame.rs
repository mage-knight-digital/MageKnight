//! Fame awards and Lost Legion "Slowing Down the Leader: Magical Seals" rules.

use mk_data::levels::LEVEL_THRESHOLDS;
use mk_types::enums::{
    ALL_MANA_COLORS, CombatPhase, GamePhase, MagicalSealsVariant, ManaColor, RoundPhase,
};
use mk_types::events::GameEvent;
use mk_types::legal_action::LegalAction;
use mk_types::rng::RngState;
use mk_types::state::{GameState, MagicalSeal, PlayerFlags};

use crate::action_result::{ApplyError, ApplyResult};
use crate::mana::{self, ManaPaymentSource};

/// 1-indexed Fame track rows sealed in Mild mode (4 basic tokens).
const MILD_SEAL_ROWS: [u32; 4] = [3, 5, 7, 9];

/// First 1-indexed Fame track row sealed in Heavy mode (Gold token).
const HEAVY_GOLD_SEAL_ROW: u32 = 2;

/// First 1-indexed Fame track row sealed with basic tokens in Heavy mode (`3..=10`).
const HEAVY_BASIC_SEAL_ROW_START: u32 = 3;

/// Last 1-indexed Fame track row sealed with basic tokens in Heavy mode (`3..=10`).
const HEAVY_BASIC_SEAL_ROW_END: u32 = 10;

/// Initialize Magical Seals for a new game from the scenario variant and RNG.
///
/// Consumes no RNG when `variant` is `None`. Returned seals are strictly ascending by `row`.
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
            let mut seals = Vec::with_capacity(
                1 + (HEAVY_BASIC_SEAL_ROW_END - HEAVY_BASIC_SEAL_ROW_START + 1) as usize,
            );
            seals.push(MagicalSeal {
                row: HEAVY_GOLD_SEAL_ROW,
                threshold: LEVEL_THRESHOLDS[(HEAVY_GOLD_SEAL_ROW - 1) as usize],
                color: ManaColor::Gold,
            });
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
            for (row, color) in (HEAVY_BASIC_SEAL_ROW_START..=HEAVY_BASIC_SEAL_ROW_END).zip(colors) {
                seals.push(MagicalSeal {
                    row,
                    threshold: LEVEL_THRESHOLDS[(row - 1) as usize],
                    color,
                });
            }
            seals
        }
    }
}

/// Lowest remaining blocking seal on the Fame track (`state.magical_seals` is sorted ascending).
pub fn lowest_blocking_seal(state: &GameState) -> Option<&MagicalSeal> {
    state.magical_seals.first()
}

/// Maximum Fame a player may advance to while blocked by the lowest remaining seal.
pub fn fame_cap(state: &GameState) -> Option<u32> {
    lowest_blocking_seal(state).map(|seal| seal.threshold.saturating_sub(1))
}

/// Initial Fame cap implied by a Magical Seals variant (independent of RNG shuffle).
pub fn initial_fame_cap(variant: Option<MagicalSealsVariant>) -> Option<u32> {
    match variant {
        None => None,
        Some(MagicalSealsVariant::Mild) => {
            Some(LEVEL_THRESHOLDS[(MILD_SEAL_ROWS[0] - 1) as usize].saturating_sub(1))
        }
        Some(MagicalSealsVariant::Heavy) => {
            Some(LEVEL_THRESHOLDS[(HEAVY_GOLD_SEAL_ROW - 1) as usize].saturating_sub(1))
        }
    }
}

/// Award `amount` Fame to `player_idx`, clamping at the lowest remaining Magical Seal.
///
/// Excess Fame above the active cap is permanently lost (never banked or retroactively restored).
/// Players already above the cap are never reduced. Returns the actual Fame delta gained.
pub fn award_fame(state: &mut GameState, player_idx: usize, amount: u32) -> u32 {
    if amount == 0 {
        return 0;
    }
    let cap = fame_cap(state);
    let player = &mut state.players[player_idx];
    let old_fame = player.fame;
    let uncapped = old_fame.saturating_add(amount);
    let new_fame = match cap {
        Some(cap) => uncapped.min(cap.max(old_fame)),
        None => uncapped,
    };
    player.fame = new_fame;
    new_fame - old_fame
}

/// Select a direct (non-Gold-wild) mana source matching `color`: token, usable die, or crystal.
fn select_direct_mana_payment(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<ManaPaymentSource> {
    if !mana::is_mana_color_allowed(state, player_idx, color) {
        return None;
    }
    let player = &state.players[player_idx];
    if let Some(index) = player.pure_mana.iter().position(|t| t.color == color) {
        return Some(ManaPaymentSource::Token { index, color });
    }
    if let Some(die) = mana::usable_source_dice(state, player_idx).find(|die| die.color == color) {
        return Some(ManaPaymentSource::Die {
            die_id: die.id.clone(),
            color,
        });
    }
    color
        .to_basic()
        .filter(|&basic| mana::crystal_count(&player.crystals, basic) > 0)
        .map(ManaPaymentSource::Crystal)
}

/// Whether `player_idx` has a direct legal source (token, usable die, or crystal) of `color`.
pub(crate) fn has_direct_mana_source(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> bool {
    select_direct_mana_payment(state, player_idx, color).is_some()
}

/// Whether `player_idx` is in an eligible window to remove the lowest Magical Seal.
///
/// Allowed during an active normal turn or non-`AssignDamage` combat when not resting,
/// without an active pending choice, and not locked into mandatory forfeit/announce/all-wounds.
pub(crate) fn can_remove_magical_seal_now(state: &GameState, player_idx: usize) -> bool {
    if state.phase != GamePhase::Round
        || state.game_ended
        || state.round_phase != RoundPhase::PlayerTurns
        || player_idx >= state.players.len()
        || !crate::legal_actions::is_active_player(state, player_idx)
        || state.pvp_combat.is_some()
        || state.pending_cooperative_assault.is_some()
        || crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx)
        || crate::legal_actions::immediate_blocking_pending_player_idx(state).is_some()
    {
        return false;
    }
    let player = &state.players[player_idx];
    if player.flags.contains(PlayerFlags::IS_RESTING) || player.pending.has_active() {
        return false;
    }
    if let Some(ref combat) = state.combat {
        return combat.phase != CombatPhase::AssignDamage;
    }
    !crate::legal_actions::utils::must_forfeit_or_announce(state, player)
        && !crate::legal_actions::utils::all_wounds_blocks_turn(state, player)
        && player.maze_entry.is_none()
}

/// Enumerate legal `RemoveMagicalSeal` actions for the lowest remaining seal.
pub(crate) fn enumerate_magical_seal_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let Some(seal) = lowest_blocking_seal(state) else {
        return;
    };
    if !can_remove_magical_seal_now(state, player_idx) {
        return;
    }

    if seal.color == ManaColor::Gold {
        for color in ALL_MANA_COLORS {
            if mana::is_mana_color_allowed(state, player_idx, color)
                && has_direct_mana_source(state, player_idx, color)
            {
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

/// Execute `LegalAction::RemoveMagicalSeal` as a free action (does not consume turn action/card play).
pub(crate) fn apply_remove_magical_seal(
    state: &mut GameState,
    player_idx: usize,
    row: u32,
    mana_color: ManaColor,
) -> Result<ApplyResult, ApplyError> {
    if !can_remove_magical_seal_now(state, player_idx) {
        return Err(ApplyError::InternalError(
            "RemoveMagicalSeal: not allowed in the current state".to_string(),
        ));
    }

    let seal = *lowest_blocking_seal(state).ok_or_else(|| {
        ApplyError::InternalError("RemoveMagicalSeal: no remaining magical seals".to_string())
    })?;
    if seal.row != row {
        return Err(ApplyError::InternalError(format!(
            "RemoveMagicalSeal: only lowest seal on row {} can be removed (got row {row})",
            seal.row
        )));
    }
    if seal.color != ManaColor::Gold && seal.color != mana_color {
        return Err(ApplyError::InternalError(format!(
            "RemoveMagicalSeal: row {} requires {:?} mana (got {mana_color:?})",
            seal.row, seal.color
        )));
    }
    if !mana::is_mana_color_allowed(state, player_idx, mana_color) {
        return Err(ApplyError::InternalError(format!(
            "RemoveMagicalSeal: {mana_color:?} mana is not allowed right now"
        )));
    }

    let payment = if seal.color == ManaColor::Gold {
        select_direct_mana_payment(state, player_idx, mana_color)
    } else {
        mana::select_mana_payment(state, player_idx, seal.color)
    }
    .ok_or_else(|| {
        ApplyError::InternalError(format!(
            "RemoveMagicalSeal: cannot afford 1 {mana_color:?} mana"
        ))
    })?;

    mana::consume_mana_payment_plan(state, player_idx, &[payment])
        .map_err(|msg| ApplyError::InternalError(format!("RemoveMagicalSeal: {msg}")))?;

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
