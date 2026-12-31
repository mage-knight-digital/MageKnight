//! Move/influence conversions, hero assault, thug damage, unit maintenance,
//! and terrain cost reduction handlers.

use mk_data::cards::CARD_BRAEVALAR_DRUIDIC_PATHS;
use mk_types::enums::*;
use mk_types::ids::{CardId, UnitInstanceId};
use mk_types::state::*;

use super::{ApplyError, ApplyResult};

pub(super) fn apply_convert_move_to_attack(
    state: &mut GameState,
    player_idx: usize,
    move_points: u32,
    attack_type: mk_types::modifier::CombatValueType,
) -> Result<ApplyResult, ApplyError> {
    if state.players[player_idx].move_points < move_points {
        return Err(ApplyError::InternalError(format!(
            "ConvertMoveToAttack: need {} move points, have {}",
            move_points, state.players[player_idx].move_points
        )));
    }

    let cost_per_point = crate::modifiers::effective_move_to_attack_cost(
        &state.active_modifiers,
        &state.players[player_idx].id,
        attack_type,
        Some(move_points),
    )
    .ok_or_else(|| {
        ApplyError::InternalError("ConvertMoveToAttack: no matching modifier for amount".into())
    })?;

    if attack_type == mk_types::modifier::CombatValueType::Ranged
        && crate::pvp::is_pvp_ranged_blocked(state, player_idx)
    {
        return Err(ApplyError::InternalError(
            "ConvertMoveToAttack: ranged attacks blocked by PvP fortification".into(),
        ));
    }

    let attack_points = move_points / cost_per_point;
    let in_pvp = state.pvp_combat.is_some();
    state.players[player_idx].move_points -= move_points;
    match attack_type {
        mk_types::modifier::CombatValueType::Attack => {
            if in_pvp {
                crate::combat::apply_attack_with_modifiers(
                    state,
                    player_idx,
                    attack_points,
                    CombatType::Melee,
                    Element::Physical,
                );
            } else {
                let player = &mut state.players[player_idx];
                player.combat_accumulator.attack.normal += attack_points;
                player.combat_accumulator.attack.normal_elements.physical += attack_points;
            }
        }
        mk_types::modifier::CombatValueType::Ranged => {
            if let Some(options) = crate::effect_queue::bow_transformation_options(
                state,
                player_idx,
                attack_points,
                CombatType::Ranged,
                Element::Physical,
            ) {
                state.players[player_idx].pending.active = Some(
                    mk_types::pending::ActivePending::Choice(mk_types::pending::PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: Vec::new(),
                        movement_bonus_applied: false,
                        resolution: mk_types::pending::ChoiceResolution::Standard,
                    }),
                );
            } else if in_pvp {
                crate::combat::apply_attack_with_modifiers(
                    state,
                    player_idx,
                    attack_points,
                    CombatType::Ranged,
                    Element::Physical,
                );
            } else {
                let player = &mut state.players[player_idx];
                player.combat_accumulator.attack.ranged += attack_points;
                player.combat_accumulator.attack.ranged_elements.physical += attack_points;
            }
        }
        _ => {
            return Err(ApplyError::InternalError(format!(
                "ConvertMoveToAttack: unsupported attack type {:?}",
                attack_type
            )));
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_convert_influence_to_block(
    state: &mut GameState,
    player_idx: usize,
    influence_points: u32,
    element: Option<Element>,
) -> Result<ApplyResult, ApplyError> {
    if state.players[player_idx].influence_points < influence_points {
        return Err(ApplyError::InternalError(format!(
            "ConvertInfluenceToBlock: need {} influence, have {}",
            influence_points, state.players[player_idx].influence_points
        )));
    }

    let cost_per_point = crate::modifiers::effective_influence_to_block_cost(
        &state.active_modifiers,
        &state.players[player_idx].id,
        element,
        Some(influence_points),
    )
    .ok_or_else(|| {
        ApplyError::InternalError(
            "ConvertInfluenceToBlock: no matching modifier for amount".into(),
        )
    })?;

    let block_points = influence_points / cost_per_point;

    let player = &mut state.players[player_idx];
    player.influence_points -= influence_points;
    player.combat_accumulator.block += block_points;
    match element {
        None | Some(Element::Physical) => {
            player.combat_accumulator.block_elements.physical += block_points;
        }
        Some(Element::Fire) => {
            player.combat_accumulator.block_elements.fire += block_points;
        }
        Some(Element::Ice) => {
            player.combat_accumulator.block_elements.ice += block_points;
        }
        Some(Element::ColdFire) => {
            player.combat_accumulator.block_elements.cold_fire += block_points;
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_block_boost(
    state: &mut GameState,
    player_idx: usize,
    element: Element,
) -> Result<ApplyResult, ApplyError> {
    // Find a CombatValue::Block modifier owned by this player and decrement its amount.
    let player_id = state.players[player_idx].id.clone();
    let modifier_idx = state
        .active_modifiers
        .iter()
        .position(|m| {
            crate::modifiers::modifier_applies_to_player(m, &player_id)
                && matches!(
                    &m.effect,
                    mk_types::modifier::ModifierEffect::CombatValue {
                        value_type: mk_types::modifier::CombatValueType::Block,
                        element: None,
                        amount,
                    } if *amount > 0
                )
        })
        .ok_or_else(|| {
            ApplyError::InternalError("ApplyBlockBoost: no CombatValue::Block modifier".into())
        })?;

    // Decrement amount; remove if it hits 0.
    if let mk_types::modifier::ModifierEffect::CombatValue { amount, .. } =
        &mut state.active_modifiers[modifier_idx].effect
    {
        *amount -= 1;
        if *amount <= 0 {
            state.active_modifiers.remove(modifier_idx);
        }
    }

    // Apply +1 to the chosen element in the block accumulator.
    let acc = &mut state.players[player_idx].combat_accumulator;
    acc.block += 1;
    match element {
        Element::Physical => acc.block_elements.physical += 1,
        Element::Fire => acc.block_elements.fire += 1,
        Element::Ice => acc.block_elements.ice += 1,
        Element::ColdFire => acc.block_elements.cold_fire += 1,
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_pay_heroes_assault_influence(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    crate::combat_resolution::validate_pay_heroes_assault_influence(state, player_idx)
        .map_err(|msg| ApplyError::InternalError(msg.into()))?;

    state.players[player_idx].influence_points -= mk_data::units::HEROES_ASSAULT_INFLUENCE_COST;
    let combat = state.combat.as_deref_mut().ok_or_else(|| {
        ApplyError::InternalError("PayHeroesAssault: not in combat".into())
    })?;
    combat.paid_heroes_assault_influence = true;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_pay_thugs_damage_influence(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    crate::combat_resolution::validate_pay_thugs_damage_influence(
        state,
        player_idx,
        unit_instance_id,
    )
    .map_err(|msg| ApplyError::InternalError(msg.into()))?;

    let player_id = state.players[player_idx].id.clone();
    state.players[player_idx].influence_points -= mk_data::units::THUGS_DAMAGE_INFLUENCE_COST;
    let combat = state.combat.as_deref_mut().ok_or_else(|| {
        ApplyError::InternalError("PayThugsDamage: not in combat".into())
    })?;
    combat.record_thugs_damage_influence_payment(&player_id, unit_instance_id);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

/// Whether `unit_instance_id` may be voluntarily disbanded during `UnitMaintenance`
/// (Magic Familiars). A Bonds of Loyalty unit cannot be disbanded while the player
/// holds at least one crystal, though forced disband at 0 crystals remains legal.
pub(crate) fn can_disband_in_unit_maintenance(
    player: &PlayerState,
    unit_instance_id: &UnitInstanceId,
) -> bool {
    if player.bonds_of_loyalty_unit_instance_id.as_ref() != Some(unit_instance_id) {
        return true;
    }
    player.crystals.red == 0
        && player.crystals.blue == 0
        && player.crystals.green == 0
        && player.crystals.white == 0
}

pub(super) fn apply_resolve_unit_maintenance(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
    keep_unit: bool,
    crystal_color: Option<BasicManaColor>,
    new_mana_token_color: Option<BasicManaColor>,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ActivePending;

    if keep_unit {
        // Deduct 1 crystal of the chosen color
        let color = crystal_color.ok_or_else(|| {
            ApplyError::InternalError("ResolveUnitMaintenance keep: no crystal color".into())
        })?;
        let token_color = new_mana_token_color.ok_or_else(|| {
            ApplyError::InternalError("ResolveUnitMaintenance keep: no token color".into())
        })?;

        let player = &mut state.players[player_idx];
        let crystal_ref = match color {
            BasicManaColor::Red => &mut player.crystals.red,
            BasicManaColor::Blue => &mut player.crystals.blue,
            BasicManaColor::Green => &mut player.crystals.green,
            BasicManaColor::White => &mut player.crystals.white,
        };
        if *crystal_ref == 0 {
            return Err(ApplyError::InternalError(format!(
                "ResolveUnitMaintenance: no {:?} crystal",
                color
            )));
        }
        *crystal_ref -= 1;

        // Update unit's mana token
        let unit = player
            .units
            .iter_mut()
            .find(|u| u.instance_id == *unit_instance_id)
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "ResolveUnitMaintenance: unit '{}' not found",
                    unit_instance_id.as_str()
                ))
            })?;
        unit.mana_token = Some(ManaToken {
            color: ManaColor::from(token_color),
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    } else {
        if !can_disband_in_unit_maintenance(&state.players[player_idx], unit_instance_id) {
            return Err(ApplyError::InternalError(format!(
                "ResolveUnitMaintenance: Bonds of Loyalty unit '{}' cannot be disbanded while holding a crystal",
                unit_instance_id.as_str()
            )));
        }
        // Disband: remove unit and return attached banners to discard
        let unit_idx = state.players[player_idx]
            .units
            .iter()
            .position(|u| u.instance_id == *unit_instance_id)
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "ResolveUnitMaintenance disband: unit '{}' not found",
                    unit_instance_id.as_str()
                ))
            })?;
        super::units::remove_player_unit(state, player_idx, unit_idx);
    }

    // Remove entry from pending list
    let player = &mut state.players[player_idx];
    if let Some(ActivePending::UnitMaintenance(ref mut entries)) = player.pending.active {
        entries.retain(|e| e.unit_instance_id != *unit_instance_id);
        if entries.is_empty() {
            player.pending.active = None;
            player.pending.restore_stashed_turn_start_pending();
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

const MODIFIER_PREFIX_HEX_COST_REDUCTION: &str = "druidic_hex";
const MODIFIER_PREFIX_TERRAIN_COST_REDUCTION: &str = "druidic_terrain";

enum TerrainCostReductionTarget {
    Hex(mk_types::hex::HexCoord),
    Terrain(Terrain),
}

fn apply_terrain_cost_reduction_modifier(
    state: &mut GameState,
    player_idx: usize,
    source_card_id: Option<CardId>,
    reduction: i32,
    minimum_cost: u32,
    target: TerrainCostReductionTarget,
) -> ApplyResult {
    let (prefix, terrain, coordinate) = match target {
        TerrainCostReductionTarget::Hex(coord) => (
            MODIFIER_PREFIX_HEX_COST_REDUCTION,
            mk_types::modifier::TerrainOrAll::All,
            Some(coord),
        ),
        TerrainCostReductionTarget::Terrain(terrain) => (
            MODIFIER_PREFIX_TERRAIN_COST_REDUCTION,
            mk_types::modifier::TerrainOrAll::Specific(terrain),
            None,
        ),
    };

    state.players[player_idx].pending.active = None;

    let player_id = state.players[player_idx].id.clone();
    let card_id =
        source_card_id.unwrap_or_else(|| CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS));
    crate::modifiers::push_modifier(
        state,
        player_idx,
        prefix,
        mk_types::modifier::ModifierSource::Card { card_id, player_id },
        mk_types::modifier::ModifierDuration::Turn,
        mk_types::modifier::ModifierScope::SelfScope,
        mk_types::modifier::ModifierEffect::TerrainCost {
            terrain,
            amount: reduction,
            minimum: minimum_cost,
            replace_cost: None,
            coordinate,
        },
    );

    ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    }
}

pub(super) fn apply_resolve_hex_cost_reduction(
    state: &mut GameState,
    player_idx: usize,
    coordinate: mk_types::hex::HexCoord,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::{ActivePending, TerrainCostReductionMode};

    let player = &state.players[player_idx];
    let (reduction, minimum_cost, source_card_id) = match &player.pending.active {
        Some(ActivePending::TerrainCostReduction(ref tcr))
            if tcr.mode == TerrainCostReductionMode::Hex =>
        {
            if !tcr.available_coordinates.contains(&coordinate) {
                return Err(ApplyError::InternalError(format!(
                    "ResolveHexCostReduction: coord {:?} not in available list",
                    coordinate
                )));
            }
            (tcr.reduction, tcr.minimum_cost, tcr.source_card_id.clone())
        }
        _ => {
            return Err(ApplyError::InternalError(
                "ResolveHexCostReduction: no TerrainCostReduction pending (Hex mode)".into(),
            ));
        }
    };

    if !state.map.hexes.contains_key(&coordinate.key()) {
        return Err(ApplyError::InternalError(format!(
            "ResolveHexCostReduction: hex {:?} not found on map",
            coordinate
        )));
    }

    Ok(apply_terrain_cost_reduction_modifier(
        state,
        player_idx,
        source_card_id,
        reduction,
        minimum_cost,
        TerrainCostReductionTarget::Hex(coordinate),
    ))
}

pub(super) fn apply_resolve_terrain_cost_reduction(
    state: &mut GameState,
    player_idx: usize,
    terrain: Terrain,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::{ActivePending, TerrainCostReductionMode};

    let player = &state.players[player_idx];
    let (reduction, minimum_cost, source_card_id) = match &player.pending.active {
        Some(ActivePending::TerrainCostReduction(ref tcr))
            if tcr.mode == TerrainCostReductionMode::Terrain =>
        {
            if !tcr.available_terrains.contains(&terrain) {
                return Err(ApplyError::InternalError(format!(
                    "ResolveTerrainCostReduction: terrain {:?} not in available list",
                    terrain
                )));
            }
            (tcr.reduction, tcr.minimum_cost, tcr.source_card_id.clone())
        }
        _ => {
            return Err(ApplyError::InternalError(
                "ResolveTerrainCostReduction: no TerrainCostReduction pending (Terrain mode)"
                    .into(),
            ));
        }
    };

    Ok(apply_terrain_cost_reduction_modifier(
        state,
        player_idx,
        source_card_id,
        reduction,
        minimum_cost,
        TerrainCostReductionTarget::Terrain(terrain),
    ))
}
