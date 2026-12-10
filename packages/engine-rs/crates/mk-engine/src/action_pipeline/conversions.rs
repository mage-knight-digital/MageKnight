//! Move/influence conversions, hero assault, thug damage, unit maintenance,
//! and terrain cost reduction handlers.

use mk_data::cards::CARD_BRAEVALAR_DRUIDIC_PATHS;
use mk_types::enums::*;
use mk_types::ids::CardId;
use mk_types::state::*;

use super::{ApplyError, ApplyResult};

/// Best (lowest) non-zero move-to-attack conversion rate for `attack_type`,
/// optionally constrained to rates dividing `spend`.
pub(crate) fn effective_move_to_attack_cost(
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &mk_types::ids::PlayerId,
    attack_type: mk_types::modifier::CombatValueType,
    spend: Option<u32>,
) -> Option<u32> {
    crate::modifiers::modifiers_for(modifiers, crate::modifiers::ModifierTarget::Player(player_id))
        .filter_map(|m| match &m.effect {
            mk_types::modifier::ModifierEffect::MoveToAttackConversion {
                cost_per_point,
                attack_type: at,
            } if *at == attack_type
                && *cost_per_point > 0
                && spend.is_none_or(|points| points > 0 && points.is_multiple_of(*cost_per_point)) =>
            {
                Some(*cost_per_point)
            }
            _ => None,
        })
        .min()
}

/// Best (lowest) non-zero influence-to-block conversion rate for `element`,
/// optionally constrained to rates dividing `spend`.
pub(crate) fn effective_influence_to_block_cost(
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &mk_types::ids::PlayerId,
    element: Option<Element>,
    spend: Option<u32>,
) -> Option<u32> {
    crate::modifiers::modifiers_for(modifiers, crate::modifiers::ModifierTarget::Player(player_id))
        .filter_map(|m| match &m.effect {
            mk_types::modifier::ModifierEffect::InfluenceToBlockConversion {
                cost_per_point,
                element: el,
            } if *el == element
                && *cost_per_point > 0
                && spend.is_none_or(|points| points > 0 && points.is_multiple_of(*cost_per_point)) =>
            {
                Some(*cost_per_point)
            }
            _ => None,
        })
        .min()
}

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

    let cost_per_point = effective_move_to_attack_cost(
        &state.active_modifiers,
        &state.players[player_idx].id,
        attack_type,
        Some(move_points),
    )
    .ok_or_else(|| {
        ApplyError::InternalError("ConvertMoveToAttack: no matching modifier for amount".into())
    })?;

    let attack_points = move_points / cost_per_point;
    let player = &mut state.players[player_idx];
    player.move_points -= move_points;
    match attack_type {
        mk_types::modifier::CombatValueType::Attack => {
            player.combat_accumulator.attack.normal += attack_points;
            player.combat_accumulator.attack.normal_elements.physical += attack_points;
        }
        mk_types::modifier::CombatValueType::Ranged => {
            player.combat_accumulator.attack.ranged += attack_points;
            player.combat_accumulator.attack.ranged_elements.physical += attack_points;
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

    let cost_per_point = effective_influence_to_block_cost(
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
    undo_stack: &mut crate::undo::UndoStack,
) -> Result<ApplyResult, ApplyError> {
    crate::combat_resolution::validate_pay_heroes_assault_influence(state, player_idx)
        .map_err(|msg| ApplyError::InternalError(msg.into()))?;

    undo_stack.save(state);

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
    undo_stack: &mut crate::undo::UndoStack,
) -> Result<ApplyResult, ApplyError> {
    crate::combat_resolution::validate_pay_thugs_damage_influence(
        state,
        player_idx,
        unit_instance_id,
    )
    .map_err(|msg| ApplyError::InternalError(msg.into()))?;

    undo_stack.save(state);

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
        // Disband: remove unit
        let player = &mut state.players[player_idx];
        let unit_idx = player
            .units
            .iter()
            .position(|u| u.instance_id == *unit_instance_id)
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "ResolveUnitMaintenance disband: unit '{}' not found",
                    unit_instance_id.as_str()
                ))
            })?;
        player.units.remove(unit_idx);

        // Clear bonds_of_loyalty if matching
        if player
            .bonds_of_loyalty_unit_instance_id
            .as_ref()
            .is_some_and(|id| id == unit_instance_id)
        {
            player.bonds_of_loyalty_unit_instance_id = None;
        }

        // Remove attached banners for this unit
        player
            .attached_banners
            .retain(|b| b.unit_instance_id != *unit_instance_id);
    }

    // Remove entry from pending list
    let player = &mut state.players[player_idx];
    if let Some(ActivePending::UnitMaintenance(ref mut entries)) = player.pending.active {
        entries.retain(|e| e.unit_instance_id != *unit_instance_id);
        if entries.is_empty() {
            player.pending.active = None;
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_resolve_hex_cost_reduction(
    state: &mut GameState,
    player_idx: usize,
    coordinate: mk_types::hex::HexCoord,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::{ActivePending, TerrainCostReductionMode};

    let player = &state.players[player_idx];
    let (reduction, minimum_cost) = match &player.pending.active {
        Some(ActivePending::TerrainCostReduction(ref tcr))
            if tcr.mode == TerrainCostReductionMode::Hex =>
        {
            if !tcr.available_coordinates.contains(&coordinate) {
                return Err(ApplyError::InternalError(format!(
                    "ResolveHexCostReduction: coord {:?} not in available list",
                    coordinate
                )));
            }
            (tcr.reduction, tcr.minimum_cost)
        }
        _ => {
            return Err(ApplyError::InternalError(
                "ResolveHexCostReduction: no TerrainCostReduction pending (Hex mode)".into(),
            ));
        }
    };

    // Clear pending
    state.players[player_idx].pending.active = None;

    // Determine the terrain at target coordinate
    let terrain = state
        .map
        .hexes
        .get(&coordinate.key())
        .map(|h| h.terrain)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "ResolveHexCostReduction: hex {:?} not found on map",
                coordinate
            ))
        })?;

    // Add a TerrainCost modifier for this specific terrain with Turn duration
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        "druidic_hex",
        mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            player_id,
        },
        mk_types::modifier::ModifierDuration::Turn,
        mk_types::modifier::ModifierScope::SelfScope,
        mk_types::modifier::ModifierEffect::TerrainCost {
            terrain: mk_types::modifier::TerrainOrAll::Specific(terrain),
            amount: reduction,
            minimum: minimum_cost,
            replace_cost: Some(minimum_cost),
        },
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_resolve_terrain_cost_reduction(
    state: &mut GameState,
    player_idx: usize,
    terrain: Terrain,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::{ActivePending, TerrainCostReductionMode};

    let player = &state.players[player_idx];
    let (reduction, minimum_cost) = match &player.pending.active {
        Some(ActivePending::TerrainCostReduction(ref tcr))
            if tcr.mode == TerrainCostReductionMode::Terrain =>
        {
            if !tcr.available_terrains.contains(&terrain) {
                return Err(ApplyError::InternalError(format!(
                    "ResolveTerrainCostReduction: terrain {:?} not in available list",
                    terrain
                )));
            }
            (tcr.reduction, tcr.minimum_cost)
        }
        _ => {
            return Err(ApplyError::InternalError(
                "ResolveTerrainCostReduction: no TerrainCostReduction pending (Terrain mode)"
                    .into(),
            ));
        }
    };

    // Clear pending
    state.players[player_idx].pending.active = None;

    // Add a TerrainCost modifier for this terrain type with Turn duration
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        "druidic_terrain",
        mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
            player_id,
        },
        mk_types::modifier::ModifierDuration::Turn,
        mk_types::modifier::ModifierScope::SelfScope,
        mk_types::modifier::ModifierEffect::TerrainCost {
            terrain: mk_types::modifier::TerrainOrAll::Specific(terrain),
            amount: reduction,
            minimum: minimum_cost,
            replace_cost: Some(minimum_cost),
        },
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}
